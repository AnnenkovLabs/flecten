//! The chats behind recorded changes.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use fl_base::Result;
use fl_events::storage::{SessionListOptions, SessionSummary};
use fl_events::{Event, EventKind, is_user_message};
use fl_ports::{SessionLogs, TimedEvent};

use super::edits::Edit;
use super::first_line;

/// Chats, whose changes are whose, and what was asked of each.
pub(super) struct KnownChats {
    logs: Arc<dyn SessionLogs>,
    summaries: HashMap<String, SessionSummary>,
    /// The chat behind a session: workers and subagents write under ids of their own.
    owners: HashMap<String, String>,
    journals: HashMap<String, Arc<Vec<TimedEvent>>>,
}

/// Names the chat of every unknown session this event tells of.
fn claim(
    event: &Event,
    chat: &str,
    unknown: &mut HashSet<String>,
    owners: &mut HashMap<String, String>,
) {
    match &event.kind {
        EventKind::WorkerEvent { event } => claim(event, chat, unknown, owners),
        EventKind::SubagentEvent { event, .. } => {
            if unknown.remove(&event.session_id) {
                owners.insert(event.session_id.clone(), chat.to_owned());
            }
            claim(event, chat, unknown, owners);
        }
        _ => {}
    }
}

/// What was asked of a chat, unless it went on by itself.
fn asked(event: &Event) -> Option<&str> {
    match &event.kind {
        EventKind::SessionStarted(run) => {
            let itself = [run.internal, run.resumed, run.continuation].contains(&Some(true));
            (!itself).then_some(run.prompt.as_str())
        }
        EventKind::SteerApplied(steer) => Some(&steer.text),
        _ => None,
    }
}

impl KnownChats {
    pub(super) async fn load(logs: Arc<dyn SessionLogs>, edits: &[Arc<Edit>]) -> Result<Self> {
        let list = logs.list(SessionListOptions::default()).await?;
        let mut owners = HashMap::new();
        for chat in &list {
            owners.insert(chat.id.clone(), chat.id.clone());
            owners.insert(format!("{}_worker", chat.id), chat.id.clone());
        }
        let mut unknown = HashSet::new();
        for edit in edits {
            let session = edit
                .checkpoint
                .session_id
                .as_ref()
                .filter(|id| !id.is_empty());
            unknown.extend(session.filter(|id| !owners.contains_key(*id)).cloned());
        }
        let order: Vec<String> = list.iter().map(|chat| chat.id.clone()).collect();
        let summaries = list
            .into_iter()
            .map(|chat| (chat.id.clone(), chat))
            .collect();
        let mut known = Self {
            logs,
            summaries,
            owners,
            journals: HashMap::new(),
        };
        for chat in order {
            if unknown.is_empty() {
                break;
            }
            for event in known.journal(&chat).await.iter() {
                claim(&event.event, &chat, &mut unknown, &mut known.owners);
            }
        }
        Ok(known)
    }

    pub(super) fn summary(&self, chat: &str) -> Option<&SessionSummary> {
        self.summaries.get(chat)
    }

    /// The chat that made a change; its session when no chat is known for it.
    pub(super) fn chat_of<'a>(&'a self, edit: &'a Edit) -> &'a str {
        let session = edit.checkpoint.session_id.as_deref().unwrap_or_default();
        self.owners.get(session).map_or(session, String::as_str)
    }

    async fn journal(&mut self, chat: &str) -> Arc<Vec<TimedEvent>> {
        if let Some(journal) = self.journals.get(chat) {
            return Arc::clone(journal);
        }
        let journal = Arc::new(self.logs.read(chat).await.unwrap_or_default());
        self.journals.insert(chat.to_owned(), Arc::clone(&journal));
        journal
    }

    /// What the chat was asked before it made the change.
    pub(super) async fn request(&mut self, edit: &Edit) -> Option<String> {
        let chat = self.chat_of(edit).to_owned();
        let at = fl_base::time::parse_iso(&edit.checkpoint.created_at)?;
        let journal = self.journal(&chat).await;
        let before = || {
            journal
                .iter()
                .rev()
                .filter(|event| event.timestamp.unwrap_or(0) <= at)
        };
        // A led chat has no message of the user: then it is what its leader or a colleague wrote.
        let event = before()
            .find(|event| is_user_message(&event.event))
            .or_else(|| before().find(|event| asked(&event.event).is_some()))?;
        asked(&event.event).map(first_line)
    }
}
