//! What a session shows of itself: its phase, and a number that grows with every change.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use fl_base::hash::uuid;
use fl_base::time::now_ms;
use fl_events::queue::{QueueItem, QueueItemState};
use fl_events::{Event, EventKind, RunStopReason};
use fl_proto::session_state::{QueueImage, QueuedInput, SessionPhase, SessionState};

/// The phase after an event.
pub fn phase_from_event(event: &Event, previous: SessionPhase) -> SessionPhase {
    match &event.kind {
        EventKind::SessionStarted(_)
        | EventKind::TurnStarted { .. }
        | EventKind::ToolStarted { .. }
        | EventKind::MessageReset { .. } => SessionPhase::Running,
        EventKind::MessageDelta { .. } => SessionPhase::Writing,
        EventKind::MessageFinished(message) if !message.tool_calls.is_empty() => {
            SessionPhase::Running
        }
        EventKind::RunInterrupted { .. } => SessionPhase::Stopped,
        EventKind::SessionFinished { result } => match result.stop_reason {
            RunStopReason::Stopped | RunStopReason::Budget => SessionPhase::Stopped,
            RunStopReason::Error | RunStopReason::MaxTurns => SessionPhase::Failed,
            _ => SessionPhase::Idle,
        },
        EventKind::Error(error) if error.code == "run_failed" => SessionPhase::Failed,
        _ => previous,
    }
}

/// Whether the event changes something of the state besides its phase.
fn is_structural(event: &Event) -> bool {
    matches!(
        &event.kind,
        EventKind::SessionStarted(_)
            | EventKind::SessionFinished { .. }
            | EventKind::TurnStarted { .. }
            | EventKind::ApprovalRequested { .. }
            | EventKind::ApprovalResolved { .. }
            | EventKind::QuestionRequested { .. }
            | EventKind::QuestionResolved { .. }
            | EventKind::JobStarted { .. }
            | EventKind::JobFinished { .. }
            | EventKind::SteerApplied { .. }
            | EventKind::ContextCompaction { .. }
            | EventKind::ContextCompacted { .. }
            | EventKind::PlanChanged { .. }
    )
}

/// The messages that still wait, with their pictures.
pub(crate) fn queued_inputs(items: &[QueueItem]) -> Vec<QueuedInput> {
    let waits = |item: &&QueueItem| match item.state {
        QueueItemState::Pending => true,
        QueueItemState::Sending => item.dispatched_at.is_some(),
        _ => false,
    };
    items.iter().filter(waits).map(queued_input).collect()
}

fn queued_input(item: &QueueItem) -> QueuedInput {
    let media = item
        .attachment_snapshot
        .iter()
        .flat_map(|snapshot| &snapshot.media);
    let images: Vec<QueueImage> = media
        .filter(|file| file.media_type.as_str().starts_with("image/"))
        .map(|file| QueueImage {
            id: file.id.clone(),
            media_type: file.media_type.as_str().to_owned(),
            bytes: file.bytes,
            name: file.name.clone(),
            inline: file.inline.clone(),
        })
        .collect();
    QueuedInput {
        id: item.id.clone(),
        text: item.text.clone(),
        mode: item.mode,
        actor: item.actor,
        orchestrator: item.orchestrator.clone(),
        state: item.state,
        dispatched_at: item.dispatched_at.and_then(|at| i64::try_from(at).ok()),
        attachments: item.attachments.clone(),
        images: (!images.is_empty()).then_some(images),
        contexts: item.contexts.clone(),
    }
}

/// Counts the changes of the state of one session.
pub(crate) struct StatePublisher {
    epoch: String,
    inner: Mutex<Inner>,
}

struct Inner {
    phase: SessionPhase,
    interrupted: bool,
    revision: u64,
    published: u64,
    last: Option<SessionState>,
}

impl StatePublisher {
    pub fn new(phase: Option<SessionPhase>, interrupted: bool) -> Self {
        static EPOCHS: AtomicU64 = AtomicU64::new(0);
        let number = EPOCHS.fetch_add(1, Ordering::Relaxed) + 1;
        Self {
            epoch: format!("{:015}-{number:08}-{}", now_ms(), uuid()),
            inner: Mutex::new(Inner {
                phase: phase.unwrap_or(SessionPhase::Idle),
                interrupted,
                revision: 0,
                published: 0,
                last: None,
            }),
        }
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn enter(&self, phase: SessionPhase) {
        self.inner().phase = phase;
    }

    /// Takes in an event and tells whether the state may be another one now.
    pub fn note(&self, event: &Event) -> bool {
        let mut inner = self.inner();
        let previous = inner.phase;
        inner.phase = phase_from_event(event, previous);
        match &event.kind {
            EventKind::SessionStarted(_) => inner.interrupted = false,
            EventKind::RunInterrupted { .. } => inner.interrupted = true,
            _ => {}
        }
        previous != inner.phase || is_structural(event)
    }

    /// Fills in what the publisher knows: the phase, and the number of the state.
    pub fn stamp(&self, mut state: SessionState) -> SessionState {
        let mut inner = self.inner();
        state.epoch.clone_from(&self.epoch);
        state.phase = inner.phase;
        state.interrupted = inner.interrupted;
        // The time of a running command changes with every look, which is no change of state.
        let mut comparable = state.clone();
        for job in &mut comparable.jobs {
            job.duration_ms = 0.0;
        }
        if inner.last.as_ref() != Some(&comparable) {
            inner.revision += 1;
            inner.last = Some(comparable);
        }
        state.revision = inner.revision;
        state
    }

    /// Whether nobody was told of the newest state yet; they are from now on.
    pub fn take_unpublished(&self) -> bool {
        let mut inner = self.inner();
        let fresh = inner.revision != inner.published;
        inner.published = inner.revision;
        fresh
    }
}
