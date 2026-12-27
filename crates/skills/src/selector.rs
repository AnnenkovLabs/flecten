//! Chooses skills in a separate request while the agent is already working. The choice starts when
//! the user sends a message, so it usually ends before the Worker receives its task. The chat's own
//! cached prefix is never touched: ready skills are appended at the next step boundary.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use fl_base::redact::Redactor;
use fl_base::task::TaskScope;
use fl_base::{Abort, BoxFuture, Result};
use fl_events::usage::Usage;
use fl_events::{Event, Message};
use fl_ports::{SkillDelivery, SkillSessionPort};
use fl_proto::skills::SkillCard;
use indexmap::IndexMap;

use crate::activation::SkillActivations;
use crate::conversation::Conversations;
use crate::inference::SkillModel;
use crate::schema::Skill;
use crate::scout::{ConversationEntry, ScoutSituation, SkillPick, scout_skills};

pub(crate) const SCOUT_TIMEOUT: Duration = Duration::from_secs(60);
const NEED_TIMEOUT: Duration = Duration::from_secs(45);
const NEED_MAX_TOKENS: usize = 10_000;
pub(crate) const MAX_RECEIVERS: usize = 128;

pub(crate) const WORKER_RECIPIENT: &str = "the Worker, which carries out the task with tools. Another agent talks to the user and words the final reply, so leave out skills that only shape how a reply is written.";
pub(crate) const SINGLE_RECIPIENT: &str =
    "the agent that carries out the task and writes the reply to the user.";

/// What the background choice needs from the workspace.
pub trait ScoutDeps: Send + Sync {
    fn enabled(&self) -> bool;
    /// Trusted skills this project may use right now.
    fn skills(&self) -> Arc<Vec<Skill>>;
    fn cards<'a>(&'a self, skills: &'a [Skill]) -> BoxFuture<'a, HashMap<String, SkillCard>>;
    fn target(&self, session_id: &str) -> Option<SkillModel>;
    /// A skill the user wants to be asked about is never added silently.
    fn permitted(&self, skill: &Skill, session_id: &str) -> bool;
    fn events<'a>(&'a self, session_id: &'a str) -> BoxFuture<'a, Result<Vec<Event>>>;
    fn account(&self, session_id: &str, target: &SkillModel, usage: Usage, duration_ms: f64);
    fn secrets(&self) -> Vec<String>;
}

pub(crate) struct Receiver {
    /// Tells a newer receiver of the same session from this one.
    pub(crate) serial: u64,
    /// Chat that holds the user's conversation; the Worker of a chat is a separate receiver.
    pub(crate) owner: String,
    pub(crate) recipient: &'static str,
    pub(crate) search: Option<Abort>,
    pub(crate) picks: Vec<SkillPick>,
}

impl Drop for Receiver {
    fn drop(&mut self) {
        if let Some(search) = &self.search {
            search.cancel();
        }
    }
}

#[derive(Default)]
pub(crate) struct State {
    pub(crate) receivers: IndexMap<String, Receiver>,
    pub(crate) conversations: Conversations,
    pub(crate) serial: u64,
    pub(crate) disposed: bool,
}

pub(crate) struct Request {
    pub(crate) owner: String,
    pub(crate) id: String,
    pub(crate) recipient: &'static str,
    pub(crate) title: &'static str,
    pub(crate) text: String,
    /// The message being considered, to drop it from a log read now.
    pub(crate) message: Option<String>,
    /// The conversation as it was before this message, when it is in memory.
    pub(crate) known: Option<Vec<ConversationEntry>>,
}

pub(crate) struct Inner {
    pub(crate) deps: Arc<dyn ScoutDeps>,
    pub(crate) activations: SkillActivations,
    pub(crate) state: Mutex<State>,
}

impl Inner {
    pub(crate) fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) async fn select(&self, request: Request, signal: &Abort) -> Result<Vec<SkillPick>> {
        let Request {
            owner,
            id,
            recipient,
            title,
            text,
            message,
            known,
        } = request;
        // A protected provider needs a person's approval for every skill.
        let target = self.deps.target(&owner);
        let Some(target) = target.filter(|t| t.provider.protection().is_none()) else {
            return Ok(Vec::new());
        };
        let skills: Vec<Skill> = self
            .deps
            .skills()
            .iter()
            .filter(|skill| self.deps.permitted(skill, &id))
            .cloned()
            .collect();
        if skills.is_empty() {
            return Ok(Vec::new());
        }
        let redactor = Redactor::new(&self.deps.secrets());
        let safe = |text: &str| redactor.text(text).into_owned();
        let cards = self.deps.cards(&skills).await;
        let conversation = match known {
            Some(known) => known,
            None => {
                let events = self.deps.events(&owner).await.unwrap_or_default();
                let mut state = self.state();
                state
                    .conversations
                    .load(&owner, &events, message.as_deref())
            }
        };
        let situation = ScoutSituation {
            recipient: recipient.to_owned(),
            conversation: conversation
                .into_iter()
                .map(|entry| ConversationEntry {
                    text: safe(&entry.text),
                    ..entry
                })
                .collect(),
            active: self.activations.names(&id),
            title: title.to_owned(),
            text: safe(&text),
        };
        let account = |usage: Usage, duration: f64| {
            self.deps.account(&owner, &target, usage, duration);
        };
        let picks = scout_skills(&target, &skills, &cards, &situation, &account, signal).await?;
        let active = self.activations.names(&id);
        Ok(picks
            .into_iter()
            .filter(|pick| !active.contains(&pick.name))
            .collect())
    }
}

/// The background choice of skills of one workspace.
pub struct SkillScout {
    pub(crate) inner: Arc<Inner>,
    pub(crate) tasks: TaskScope,
}

pub(crate) struct Next<'a> {
    pub(crate) owner: &'a str,
    pub(crate) id: String,
    pub(crate) recipient: &'static str,
    pub(crate) title: &'static str,
    pub(crate) text: &'a str,
    pub(crate) message: Option<&'a str>,
}

impl SkillScout {
    pub fn new(deps: Arc<dyn ScoutDeps>, activations: SkillActivations) -> Self {
        Self {
            inner: Arc::new(Inner {
                deps,
                activations,
                state: Mutex::default(),
            }),
            tasks: TaskScope::new(&Abort::new()),
        }
    }

    /// The agent described know-how it lacks in the middle of its work.
    pub fn find<'a>(
        &'a self,
        session_id: &'a str,
        need: &'a str,
        signal: Abort,
    ) -> BoxFuture<'a, Result<Option<SkillDelivery>>> {
        Box::pin(async move {
            let request = {
                let state = self.inner.state();
                let receiver = state.receivers.get(session_id);
                let owner = receiver.map_or(session_id, |r| &r.owner).to_owned();
                Request {
                    known: state.conversations.known(&owner),
                    owner,
                    id: session_id.to_owned(),
                    recipient: receiver.map_or(SINGLE_RECIPIENT, |r| r.recipient),
                    title: "The agent needs know-how for its next step",
                    text: need.to_owned(),
                    message: None,
                }
            };
            let limit = signal.with_timeout(NEED_TIMEOUT);
            let picks = self.inner.select(request, &limit).await?;
            Ok(self
                .inner
                .deliver(session_id, picks, NEED_MAX_TOKENS, false)
                .await)
        })
    }

    /// Stops every choice in progress and waits for it.
    pub fn dispose(&self) -> BoxFuture<'static, ()> {
        {
            let mut state = self.inner.state();
            state.disposed = true;
            state.receivers.clear();
        }
        self.tasks.dispose(Duration::from_secs(5))
    }
}

impl SkillSessionPort for SkillScout {
    fn before_turn<'a>(
        &'a self,
        session_id: &'a str,
        history: &'a [Message],
        max_tokens: usize,
    ) -> BoxFuture<'a, Result<Option<SkillDelivery>>> {
        Box::pin(async move {
            let picks = {
                let mut state = self.inner.state();
                let receiver = state.receivers.get_mut(session_id);
                receiver.map_or_else(Vec::new, |r| std::mem::take(&mut r.picks))
            };
            self.inner.forget_cut(session_id, history);
            let mut wanted = self.inner.lost(session_id, history);
            if picks.is_empty() && wanted.is_empty() {
                return Ok(None);
            }
            wanted.extend(picks);
            Ok(self
                .inner
                .deliver(session_id, wanted, max_tokens, true)
                .await)
        })
    }
}
