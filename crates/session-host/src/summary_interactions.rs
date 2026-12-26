//! What the user did in generated summaries, until the model hears of it.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use fl_base::json;
use fl_base::redact::Redactor;
use fl_events::context_reference::{ContextKind, ContextReference};
use fl_proto::summary_interaction::{SummaryInteraction, SummaryInteractionDelivery};
use fl_store::pages::KnownSecrets;
use indexmap::IndexMap;
use serde_json::{Value, json};

use crate::timer::Timer;

const MAX_SESSIONS: usize = 32;
const MAX_SUMMARIES: usize = 8;
const MAX_EVENTS: usize = 6;
const MAX_DELIVERED_EVENTS: usize = 12;

/// Told when a session has something to deliver on its own.
pub(crate) type Wake = Arc<dyn Fn() + Send + Sync>;

/// shortcut: what waits is kept in memory and in small numbers, keep it with the session when it
/// has to survive a restart.
pub(crate) struct SummaryInteractions {
    /// Summaries by session, both the oldest first.
    sessions: Mutex<IndexMap<String, IndexMap<String, Batch>>>,
    wake: Wake,
    secrets: KnownSecrets,
}

/// The actions in one summary.
struct Batch {
    delivery: SummaryInteractionDelivery,
    actions: Vec<(String, Value)>,
    timer: Option<Timer>,
    elapsed: bool,
    ready: bool,
    delivered: bool,
}

impl Batch {
    /// Whether there is something new to deliver now.
    fn become_ready(&mut self) -> bool {
        let new = !self.ready && !self.actions.is_empty();
        self.ready |= new;
        new
    }
}

impl SummaryInteractions {
    pub(crate) fn new(wake: Wake, secrets: KnownSecrets) -> Arc<Self> {
        Arc::new(Self {
            sessions: Mutex::default(),
            wake,
            secrets,
        })
    }

    pub(crate) fn receive(
        self: &Arc<Self>,
        session_id: &str,
        summary_id: &str,
        event: SummaryInteraction,
    ) {
        if self.take_in(session_id, summary_id, event) {
            (self.wake)();
        }
    }

    /// Whether a batch became ready.
    fn take_in(
        self: &Arc<Self>,
        session_id: &str,
        summary_id: &str,
        event: SummaryInteraction,
    ) -> bool {
        let mut sessions = self.lock();
        let (name, mut value) = match event {
            SummaryInteraction::Configure { delivery } => {
                let timer = match delivery {
                    SummaryInteractionDelivery::AfterDelay { delay_ms } => Some(delay_ms),
                    _ => None,
                };
                if let Some(batch) = add_batch(&mut sessions, session_id, summary_id, delivery) {
                    batch.timer = timer.map(|delay| self.timer(session_id, summary_id, delay));
                }
                return false;
            }
            SummaryInteraction::Trigger {} => {
                let batch = open_batch(&mut sessions, session_id, summary_id);
                return batch.is_some_and(|batch| {
                    matches!(batch.delivery, SummaryInteractionDelivery::OnAction {})
                        && batch.become_ready()
                });
            }
            SummaryInteraction::Capture { name, value } => (name, value),
        };
        let Some(batch) = open_batch(&mut sessions, session_id, summary_id) else {
            return false;
        };
        let redactor = Redactor::new(&(self.secrets)());
        redactor.value(&mut value);
        batch
            .actions
            .push((redactor.string(&name).into_owned(), value));
        if batch.actions.len() > MAX_EVENTS {
            batch.actions.remove(0);
        }
        if let SummaryInteractionDelivery::AfterFirstInteraction { delay_ms } = batch.delivery
            && batch.timer.is_none()
            && !batch.elapsed
        {
            batch.timer = Some(self.timer(session_id, summary_id, delay_ms));
        }
        batch.elapsed && batch.become_ready()
    }

    /// Sessions that have something to deliver on its own.
    pub(crate) fn pending(&self) -> Vec<String> {
        let sessions = self.lock();
        let ready = sessions
            .iter()
            .filter(|(_, batches)| batches.values().any(|batch| batch.ready));
        ready.map(|(id, _)| id.clone()).collect()
    }

    /// Takes what waits: with a message of the user what goes along with it, otherwise also what is
    /// ready on its own.
    pub(crate) fn take(&self, session_id: &str, user_message: bool) -> Option<ContextReference> {
        let mut sessions = self.lock();
        let mut lines = Vec::new();
        for (summary_id, batch) in sessions.get_mut(session_id)? {
            let next = matches!(batch.delivery, SummaryInteractionDelivery::NextMessage {});
            if batch.actions.is_empty() || !(if next { user_message } else { batch.ready }) {
                continue;
            }
            for (name, value) in batch.actions.drain(..) {
                let action = json!({ "summaryId": summary_id, "name": name, "value": value });
                lines.push(json::stringify(&action));
            }
            batch.ready = false;
            batch.delivered |=
                !next && !matches!(batch.delivery, SummaryInteractionDelivery::OnAction {});
        }
        if lines.is_empty() {
            return None;
        }
        Some(ContextReference {
            kind: ContextKind::SummaryInteraction,
            source: "HTML summary".into(),
            label: "HTML summary interactions".into(),
            text: lines[lines.len().saturating_sub(MAX_DELIVERED_EVENTS)..].join("\n"),
        })
    }

    /// Forgets the summaries of a session.
    pub(crate) fn clear(&self, session_id: &str) {
        self.lock().shift_remove(session_id);
    }

    /// Forgets the actions so far; later ones count again.
    pub(crate) fn cancel_pending(&self, session_id: &str) {
        for batch in self
            .lock()
            .get_mut(session_id)
            .into_iter()
            .flat_map(IndexMap::values_mut)
        {
            batch.actions.clear();
            batch.ready = false;
            if let SummaryInteractionDelivery::AfterFirstInteraction { .. } = batch.delivery {
                batch.timer = None;
                batch.elapsed = false;
            }
        }
    }

    pub(crate) fn dispose(&self) {
        self.lock().clear();
    }

    fn timer(self: &Arc<Self>, session_id: &str, summary_id: &str, delay_ms: u64) -> Timer {
        let (session_id, summary_id) = (session_id.to_owned(), summary_id.to_owned());
        let owner = Arc::downgrade(self);
        let elapse = move || {
            if let Some(owner) = owner.upgrade()
                && owner.elapse(&session_id, &summary_id)
            {
                (owner.wake)();
            }
        };
        Timer::after(
            "summary delay",
            Duration::from_millis(delay_ms),
            Box::new(elapse),
        )
    }

    /// The time of a summary is over. Whether something is ready now.
    fn elapse(&self, session_id: &str, summary_id: &str) -> bool {
        let mut sessions = self.lock();
        let Some(batch) = open_batch(&mut sessions, session_id, summary_id) else {
            return false;
        };
        // Without a timer this one was stopped while it woke up.
        if batch.timer.take().is_none() {
            return false;
        }
        batch.elapsed = true;
        batch.become_ready()
    }

    fn lock(&self) -> MutexGuard<'_, IndexMap<String, IndexMap<String, Batch>>> {
        self.sessions.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Adds a summary the session does not know yet, in place of the oldest when there are too many.
fn add_batch<'a>(
    sessions: &'a mut IndexMap<String, IndexMap<String, Batch>>,
    session_id: &str,
    summary_id: &str,
    delivery: SummaryInteractionDelivery,
) -> Option<&'a mut Batch> {
    if !sessions.contains_key(session_id) && sessions.len() == MAX_SESSIONS {
        sessions.shift_remove_index(0);
    }
    let batches = sessions.entry(session_id.into()).or_default();
    if batches.contains_key(summary_id) {
        return None;
    }
    if batches.len() == MAX_SUMMARIES {
        batches.shift_remove_index(0);
    }
    let batch = Batch {
        delivery,
        actions: Vec::new(),
        timer: None,
        elapsed: false,
        ready: false,
        delivered: false,
    };
    Some(batches.entry(summary_id.into()).or_insert(batch))
}

fn open_batch<'a>(
    sessions: &'a mut IndexMap<String, IndexMap<String, Batch>>,
    session_id: &str,
    summary_id: &str,
) -> Option<&'a mut Batch> {
    sessions
        .get_mut(session_id)?
        .get_mut(summary_id)
        .filter(|batch| !batch.delivered)
}
