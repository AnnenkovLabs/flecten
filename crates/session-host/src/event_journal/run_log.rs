//! What a window needs to rebuild one run.

use fl_events::{Event, EventKind};
use fl_ports::StampedEvent;
use fl_proto::task_progress::is_task_progress_settled;

use super::streams::{piece, same_text, stream_kind};
use crate::leaf::{leaf, same_scope};

const MAX_EVENTS_PER_RUN: usize = 20_000;

/// The events of the current or last run of a session.
#[derive(Default)]
pub(super) struct RunLog {
    pub(super) events: Vec<StampedEvent>,
    pub(super) running: bool,
    pub(super) worker_running: bool,
}

impl RunLog {
    pub(super) fn active(&self) -> bool {
        self.running || self.worker_running
    }

    /// The log of a new run, with the progress of the task it goes on with.
    pub(super) fn next(previous: Option<Self>, started: StampedEvent, own_task: bool) -> Self {
        let worker_running = previous.as_ref().is_some_and(|run| run.worker_running);
        let progress = previous.and_then(|run| {
            run.events
                .into_iter()
                .rfind(|entry| matches!(entry.event.kind, EventKind::TaskProgress { .. }))
        });
        let carried = progress.filter(|entry| match &entry.event.kind {
            EventKind::TaskProgress { progress } => {
                own_task || worker_running || !is_task_progress_settled(progress.status)
            }
            _ => false,
        });
        let events = carried.into_iter().chain([started]).collect();
        Self {
            events,
            running: true,
            worker_running,
        }
    }

    /// Adds an event and drops those it makes redundant.
    pub(super) fn add(&mut self, mut stamped: StampedEvent) -> StampedEvent {
        let event = &stamped.event;
        if let EventKind::WorkerEvent { event } = &event.kind {
            match event.kind {
                EventKind::SessionStarted(_) => self.worker_running = true,
                EventKind::SessionFinished { .. } | EventKind::RunInterrupted { .. } => {
                    self.worker_running = false;
                }
                _ => {}
            }
        }
        match &leaf(event).kind {
            EventKind::MessageFinished(_) => {
                // The finished message replaces its pieces, but a replay needs the reasoning clock.
                stamped.reasoning_started_at = self.reasoning_start(event);
                self.drop_pieces(&stamped.event);
            }
            EventKind::MessageReset { .. } => self.drop_pieces(event),
            // Only the newest draft of a picture matters to a window that joins later, and none
            // after the call.
            EventKind::ToolFinished { call, .. } => self.drop_images(&call.id, None),
            EventKind::ToolOutput {
                call_id,
                image: Some(image),
                ..
            } => {
                self.drop_images(call_id, Some(image.index));
            }
            _ => {}
        }
        match stamped.event.kind {
            EventKind::SessionFinished { .. } => self.running = false,
            EventKind::RunInterrupted { .. } => {
                self.running = false;
                self.worker_running = false;
            }
            _ => {}
        }
        self.events.push(stamped.clone());
        self.limit();
        stamped
    }

    fn reasoning_start(&self, message: &Event) -> Option<i64> {
        let mut start = None;
        for entry in self
            .events
            .iter()
            .rev()
            .filter(|entry| same_scope(&entry.event, message))
        {
            match leaf(&entry.event).kind {
                EventKind::ReasoningDelta { .. } => start = Some(entry.timestamp),
                EventKind::MessageFinished(_)
                | EventKind::MessageReset { .. }
                | EventKind::TurnStarted { .. } => break,
                _ => {}
            }
        }
        start
    }

    fn drop_pieces(&mut self, message: &Event) {
        self.events.retain(|entry| {
            stream_kind(&entry.event).is_none() || !same_scope(&entry.event, message)
        });
    }

    fn drop_images(&mut self, call: &str, index: Option<u64>) {
        self.events.retain(|entry| match &leaf(&entry.event).kind {
            EventKind::ToolOutput {
                call_id,
                image: Some(image),
                ..
            } => call_id != call || index.is_some_and(|index| index != image.index),
            _ => true,
        });
    }

    fn limit(&mut self) {
        if self.events.len() <= MAX_EVENTS_PER_RUN {
            return;
        }
        self.join_pieces();
        if self.events.len() > MAX_EVENTS_PER_RUN {
            // shortcut: a run with more than 20000 events beside its text keeps the newest ones,
            // page the journal from the disk when windows need the start of such a run.
            self.events
                .drain(1..=self.events.len() - MAX_EVENTS_PER_RUN);
        }
    }

    /// Joins neighbouring pieces of one text, so long reasoning never pushes out other events.
    fn join_pieces(&mut self) {
        let mut joined: Vec<StampedEvent> = Vec::new();
        for mut entry in std::mem::take(&mut self.events) {
            match joined.last_mut() {
                Some(last) if same_text(&last.event, &entry.event) => {
                    let text = piece(&mut last.event)
                        .map(std::mem::take)
                        .unwrap_or_default();
                    if let Some(piece) = piece(&mut entry.event) {
                        piece.insert_str(0, &text);
                    }
                    entry.timestamp = last.timestamp;
                    *last = entry;
                }
                _ => joined.push(entry),
            }
        }
        self.events = joined;
    }
}
