//! Numbers events and keeps the current run of each session in memory.

mod run_log;
mod streams;

use fl_base::redact::Redactor;
use fl_base::time::now_ms;
use fl_events::{Event, EventKind};
use fl_ports::{JournalReplay, StampedEvent};
use fl_proto::actor::Actor;
use fl_store::pages::KnownSecrets;
use indexmap::IndexMap;

use crate::clean::clean_event;
use crate::leaf::{leaf, of_subagent, same_scope, within};
use run_log::RunLog;
use streams::{LiveStreams, stream_kind};

const MAX_SESSIONS: usize = 32;

/// Gives a window that loads again everything of a live run. Keys are masked here, before the live
/// stream and the replay. Pieces of a finished message are dropped: the message has the same text.
pub struct EventJournal {
    secrets: KnownSecrets,
    seq: u64,
    runs: IndexMap<String, RunLog>,
    streams: LiveStreams,
}

impl EventJournal {
    pub fn new(secrets: KnownSecrets) -> Self {
        Self {
            secrets,
            seq: 0,
            runs: IndexMap::new(),
            streams: LiveStreams::default(),
        }
    }

    /// Numbers an event. Text that was held back comes out before the event that ends it.
    pub fn accept(&mut self, mut event: Event) -> Vec<StampedEvent> {
        let secrets = (self.secrets)();
        let rest = self.end_streams(&event);
        let mut accepted: Vec<_> = rest.into_iter().map(|event| self.record(event)).collect();
        if stream_kind(&event).is_some() {
            self.streams.mask(&mut event, &secrets);
        } else {
            event = clean_event(event, &Redactor::new(&secrets));
        }
        accepted.push(self.record(event));
        accepted
    }

    /// Highest number given so far.
    pub fn seq(&self) -> u64 {
        self.seq
    }

    /// The current or last run of a session.
    pub fn replay(&self, session_id: &str) -> JournalReplay {
        let run = self.runs.get(session_id);
        JournalReplay {
            session_id: session_id.into(),
            events: run.map(|run| run.events.clone()).unwrap_or_default(),
            seq: self.seq,
            running: run.is_some_and(RunLog::active),
        }
    }

    /// Drops what is kept of a session.
    pub fn forget(&mut self, session_id: &str) {
        self.runs.shift_remove(session_id);
        self.streams.forget(session_id);
    }

    fn end_streams(&mut self, event: &Event) -> Vec<Event> {
        match &leaf(event).kind {
            EventKind::MessageFinished(_) | EventKind::SessionFinished { .. } => {
                self.streams.finish(&|shape| same_scope(event, shape))
            }
            EventKind::RunInterrupted { .. } => self.streams.finish(&|shape| within(event, shape)),
            EventKind::SubagentFinished { .. } => {
                self.streams.finish(&|shape| of_subagent(event, shape))
            }
            // What a lost message held back has no place any more.
            EventKind::MessageReset { .. } | EventKind::SessionStarted(_) => {
                self.streams.finish(&|shape| same_scope(event, shape));
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn record(&mut self, event: Event) -> StampedEvent {
        self.seq += 1;
        let session_id = event.session_id.clone();
        let stamped = StampedEvent {
            event,
            seq: self.seq,
            timestamp: now_ms(),
            reasoning_started_at: None,
        };
        if session_id.is_empty() {
            return stamped;
        }
        if let EventKind::SessionStarted(started) = &stamped.event.kind {
            let own_task = started.internal == Some(true) || started.actor == Some(Actor::Twin);
            let previous = self.runs.shift_remove(&session_id);
            self.runs.insert(
                session_id,
                RunLog::next(previous, stamped.clone(), own_task),
            );
            self.evict();
            return stamped;
        }
        if let Some(run) = self.runs.get_mut(&session_id) {
            return run.add(stamped);
        }
        if !matches!(stamped.event.kind, EventKind::TaskProgress { .. }) {
            return stamped;
        }
        // A Worker that goes on does so without a new run of its chat.
        let stamped = self.runs.entry(session_id).or_default().add(stamped);
        self.evict();
        stamped
    }

    fn evict(&mut self) {
        while self.runs.len() > MAX_SESSIONS {
            let Some(idle) = self
                .runs
                .iter()
                .find(|(_, run)| !run.active())
                .map(|(id, _)| id.clone())
            else {
                return;
            };
            self.forget(&idle);
        }
    }
}
