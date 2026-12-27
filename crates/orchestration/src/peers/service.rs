//! What a chat learns of the chats that work beside it, and the messages between them.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use fl_base::redact::redact;
use fl_base::time::now_ms;
use fl_base::{Abort, BoxFuture, Error, Result, prompt, task, utf16};
use fl_events::context_reference::{ContextKind, ContextReference, with_runtime_contexts};
use fl_events::storage::{AttentionAcceptance, SessionListOptions, SessionSummary};
use fl_events::{RunStopReason, ToolResult, is_user_message};
use fl_ports::{HistoryQuery, Peers, SessionLogs, SessionPool, Subscription, TimedEvent};
use fl_proto_services::chats::ChatResult;

use super::history::{file_history, recent};
use super::unread;
use crate::chats::{ChatLinks, fail};
use crate::started::hand_over;

const EXCHANGE_LIMIT: usize = 6;
const NOTE_TIMEOUT: Duration = Duration::from_secs(2);

/// What chats that work side by side need from the app.
pub struct PeerDeps {
    pub cwd: PathBuf,
    pub pool: Arc<dyn SessionPool>,
    pub logs: Arc<dyn SessionLogs>,
    /// Whether a plan is being made in a chat.
    pub planning: Arc<dyn Fn(&str) -> bool + Send + Sync>,
}

/// The chats of a project as equals of each other.
pub struct PeerService(Arc<Core>, #[allow(dead_code)] Subscription);

pub(super) struct Core {
    pub(super) deps: PeerDeps,
    /// When each message between two chats went out.
    // shortcut: lives as long as the app, so a restart allows six more; persist it if that loops.
    sent: Mutex<HashMap<[String; 2], Vec<i64>>>,
    /// Queued messages whose sender was told that they were not read.
    // shortcut: a restart forgets them, so a later failed run may tell once more; persist if noisy.
    pub(super) told: Mutex<HashSet<String>>,
}

pub(crate) fn stopped(chat: &SessionSummary) -> bool {
    let acceptance = chat
        .attention
        .as_ref()
        .and_then(|attention| attention.acceptance);
    chat.stop_reason == Some(RunStopReason::Stopped)
        || acceptance == Some(AttentionAcceptance::Stopped)
}

pub(crate) fn last_user_message(events: &[TimedEvent]) -> i64 {
    let event = events
        .iter()
        .rev()
        .find(|event| is_user_message(&event.event));
    event.and_then(|event| event.timestamp).unwrap_or(0)
}

impl PeerService {
    pub fn new(deps: PeerDeps) -> Self {
        let core = Arc::new(Core {
            deps,
            sent: Mutex::default(),
            told: Mutex::default(),
        });
        let runs = unread::watch(&core);
        Self(core, runs)
    }

    /// Runs `work` to its end; a failure becomes the result.
    fn answer(
        &self,
        work: BoxFuture<'static, Result<ToolResult>>,
    ) -> BoxFuture<'static, ToolResult> {
        let work = task::detached("peers", work);
        Box::pin(async move { work.await.unwrap_or_else(|error| fail(error.message)) })
    }
}

impl Peers for PeerService {
    fn project(&self) -> &Path {
        &self.0.deps.cwd
    }

    fn history(&self, chat: &str, query: HistoryQuery) -> BoxFuture<'static, ToolResult> {
        let (core, chat) = (Arc::clone(&self.0), chat.to_owned());
        self.answer(Box::pin(async move {
            let family = core.family(&chat).await?;
            file_history(&core.deps, family, &chat, &query).await
        }))
    }

    fn list(&self, chat: &str, signal: Abort) -> BoxFuture<'static, ToolResult> {
        let (core, chat) = (Arc::clone(&self.0), chat.to_owned());
        self.answer(Box::pin(async move { core.list(&chat, &signal).await }))
    }

    fn send(&self, chat: &str, to: &str, message: &str) -> BoxFuture<'static, ToolResult> {
        let core = Arc::clone(&self.0);
        let (chat, to, message) = (chat.to_owned(), to.to_owned(), message.to_owned());
        self.answer(Box::pin(
            async move { core.send(&chat, &to, &message).await },
        ))
    }

    fn alongside(
        &self,
        chat: Option<&str>,
        contexts: Vec<ContextReference>,
    ) -> BoxFuture<'static, Vec<ContextReference>> {
        let (core, chat) = (Arc::clone(&self.0), chat.map(str::to_owned));
        Box::pin(async move {
            // The note is a courtesy: it never delays or fails the message it travels with.
            let note = tokio::time::timeout(NOTE_TIMEOUT, core.note(chat.as_deref())).await;
            with_runtime_contexts(&contexts, vec![note.ok().and_then(Result::ok).flatten()])
        })
    }
}

impl Core {
    fn sent(&self) -> MutexGuard<'_, HashMap<[String; 2], Vec<i64>>> {
        self.sent.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) async fn sessions(&self) -> Result<Vec<SessionSummary>> {
        self.deps.logs.list(SessionListOptions::default()).await
    }

    pub(super) fn working(&self, chat: &SessionSummary) -> bool {
        self.deps.pool.busy(&chat.id)
    }

    fn recent(&self, chat: &SessionSummary) -> bool {
        self.working(chat) || recent(chat)
    }

    /// Chats this one leads or is led by: they belong to the `chats` tool.
    pub(super) async fn family(&self, chat: &str) -> Result<HashSet<String>> {
        // Read anew each time: the service of led chats writes this file through its own instance.
        let links = ChatLinks::new(&self.deps.cwd).list().await?;
        let other = |link: crate::chats::ChatLink| match chat {
            chat if link.leader == chat => Some(link.chat),
            chat if link.chat == chat => Some(link.leader),
            _ => None,
        };
        Ok(links.into_iter().filter_map(other).collect())
    }

    pub(super) async fn colleagues(&self, chat: Option<&str>) -> Result<Vec<SessionSummary>> {
        let family = self.family(chat.unwrap_or_default()).await?;
        let mut found = self.sessions().await?;
        found.retain(|other| {
            Some(other.id.as_str()) != chat && !family.contains(&other.id) && self.recent(other)
        });
        Ok(found)
    }

    /// The chat a message may go to.
    async fn addressee<'a>(
        &self,
        own: &str,
        to: &str,
        all: &'a [SessionSummary],
    ) -> Result<&'a SessionSummary> {
        if to == own {
            return Err(Error::invalid("A chat cannot write to itself."));
        }
        let Some(chat) = all.iter().find(|chat| chat.id == to) else {
            return Err(Error::invalid(format!(
                "There is no chat {to} in this project. Use chats_working_nearby to find one."
            )));
        };
        let refusal = if self.family(own).await?.contains(to) {
            format!(
                "One of you leads the other. A chat that has the `chats` tool reaches chat {to} with it."
            )
        } else if stopped(chat) {
            "The user stopped that chat, so a colleague's message does not wake it.".to_owned()
        } else if !self.recent(chat) {
            "That chat was last active more than an hour ago. Carry on or ask the user.".to_owned()
        } else {
            return Ok(chat);
        };
        Err(Error::invalid(refusal))
    }

    async fn send(&self, own: &str, to: &str, message: &str) -> Result<ToolResult> {
        if (self.deps.planning)(own) {
            return Ok(fail(
                "A plan is being made in this chat, so no other chat may be asked to work until the user approves it.",
            ));
        }
        let all = self.sessions().await?;
        let title = self.addressee(own, to, &all).await?.title.clone();
        let logs = &self.deps.logs;
        let (mine, theirs) = tokio::join!(logs.read(own), logs.read(to));
        let since = last_user_message(&mine?).max(last_user_message(&theirs?));
        let mut pair = [own.to_owned(), to.to_owned()];
        pair.sort_unstable();
        let at = now_ms();
        let refused = {
            let mut sent = self.sent();
            let times = sent.entry(pair.clone()).or_default();
            times.retain(|time| *time > since);
            let refused = times.len() >= EXCHANGE_LIMIT;
            if !refused {
                times.push(at);
            }
            refused
        };
        if refused {
            return Ok(fail(format!(
                "{EXCHANGE_LIMIT} messages went between these two chats since the user last wrote in either. Carry on with your task, or ask the user."
            )));
        }
        let label = all
            .iter()
            .find(|chat| chat.id == own)
            .map_or(own, |chat| &chat.title);
        let origin = ContextReference {
            kind: ContextKind::Task,
            source: own.to_owned(),
            label: utf16::head(label, 512).to_owned(),
            text: prompt!("chats/peer-origin.md", trim).to_string(),
        };
        let busy = self.deps.pool.busy(to);
        let pool = Arc::clone(&self.deps.pool);
        let text = redact(message).into_owned();
        if let Err(error) = hand_over(pool, own, to, text, Some(vec![origin]), busy).await {
            if let Some(times) = self.sent().get_mut(&pair) {
                times.retain(|time| *time != at);
            }
            return Ok(fail(format!(
                "The message was not delivered: {}",
                error.message
            )));
        }
        let delivered = match busy {
            true => "The working chat reads it at its next step.",
            false => "The idle chat started again with your message.",
        };
        let output = format!("{delivered} An answer arrives by itself; go on with your work.");
        let data = ChatResult::Chat {
            session_id: to.to_owned(),
            title,
            model: None,
            computer: None,
            cwd: None,
        };
        Ok(ToolResult {
            data: Some(serde_json::to_value(data)?),
            ..ToolResult::ok(output)
        })
    }
}
