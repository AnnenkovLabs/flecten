//! What a crash left behind: runs, compactions and subagents that never ended.

mod compaction;
mod orphans;
mod remote_job;
mod safety;

use fl_base::Result;
use fl_base::time::now_ms;
use fl_config::HarnessConfig;
use fl_events::event::EventKind::{RunInterrupted, SessionFinished, SessionStarted, WorkerEvent};
use fl_events::storage::{SessionListOptions, SessionSummary};
use fl_events::{Event, EventKind, RunStopReason, Validate};
use fl_ports::SessionLogs;
use fl_proto::task_progress::{TaskProgressStatus, is_task_progress_settled};
use fl_proto::worker_assignment::WorkerPhase;
use fl_store::events::project_branches;

use crate::SessionStorage;
use compaction::interrupted_compactions;
use orphans::interrupted_subagents;
use safety::{parent_allows_worker, safe_to_resume};

const LIST_LIMIT: u64 = 10_000;

/// A run that was active when the process stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterruptedRun {
    pub session_id: String,
    /// The run was itself a resume: resuming again could loop on the same crash.
    pub was_resumed: bool,
    /// A pending action or an ambiguous journal needs a decision of the user.
    pub needs_review: bool,
}

/// Ends in the journals what the last process left open, and gives the runs it cut off. The list
/// has a session as running from the start of a run to its end, so such a mark at startup means
/// that the process died in between. A session is left alone once `untouched` denies it.
pub async fn mark_interrupted(
    storage: &SessionStorage,
    untouched: &(dyn Fn(&str) -> bool + Send + Sync),
) -> Result<Vec<InterruptedRun>> {
    let options = SessionListOptions {
        limit: Some(LIST_LIMIT),
        ..SessionListOptions::default()
    };
    let mut interrupted = Vec::new();
    for session in storage.list(options).await? {
        // One damaged session must not keep the others from their recovery.
        if let Ok(Some(run)) = close_open_work(storage, &session, untouched).await {
            interrupted.push(run);
        }
    }
    Ok(interrupted)
}

/// Runs to go on with without the user: at most once per crash, and only where nothing is unclear.
pub fn auto_resumable<'a>(
    config: &HarnessConfig,
    runs: &'a [InterruptedRun],
) -> Vec<&'a InterruptedRun> {
    if !config.sessions.auto_resume {
        return Vec::new();
    }
    runs.iter()
        .filter(|run| !run.was_resumed && !run.needs_review)
        .collect()
}

/// The last progress of a task, stopped. The time while the process was down never counts, even
/// when only the final review was missing. `None` when the task had ended.
pub fn interrupted_progress(events: &[Event]) -> Option<Event> {
    let last = events
        .iter()
        .rfind(|event| matches!(event.kind, EventKind::TaskProgress { .. }))?;
    let EventKind::TaskProgress { progress } = &last.kind else {
        return None;
    };
    let mut progress = progress.clone();
    progress.validate("").ok()?;
    if is_task_progress_settled(progress.status) {
        return None;
    }
    progress.drift = None;
    progress.attention = None;
    progress.eta = None;
    progress.revision += 1;
    progress.status = TaskProgressStatus::Stopped;
    Some(Event::new(
        &last.session_id,
        EventKind::TaskProgress { progress },
    ))
}

async fn close_open_work(
    storage: &SessionStorage,
    session: &SessionSummary,
    untouched: &(dyn Fn(&str) -> bool + Send + Sync),
) -> Result<Option<InterruptedRun>> {
    let id = session.id.as_str();
    let (envelopes, damaged) = storage.recorded(id).await?;
    if !untouched(id) {
        return Ok(None);
    }
    let projection = project_branches(&envelopes)?;
    if let Some(edit) = projection.pending {
        // The process stopped between the preparation of an edit and its first message.
        let branch_id = edit.parent_branch_id;
        storage
            .persist(Event::new(id, EventKind::HistorySelected { branch_id }))
            .await?;
        return Ok(None);
    }
    let selected = projection.take_selected(envelopes).into_iter();
    let events: Vec<Event> = selected.map(|envelope| envelope.event).collect();

    if let Some(progress) = interrupted_progress(&events) {
        storage.persist(progress).await?;
    }
    for ended in interrupted_compactions(id, &events) {
        storage.persist(ended).await?;
    }
    let orphans = interrupted_subagents(id, &events);
    let has_orphans = !orphans.is_empty();
    for finished in orphans {
        storage.persist(finished).await?;
    }

    let worker: Vec<&Event> = events.iter().filter_map(inside_worker).collect();
    let worker_start = open_run(&worker);
    if let Some(start) = worker_start {
        let reason = "Worker process stopped; inspect state before continuing.".into();
        let ended = Event::new(
            &start.session_id,
            RunInterrupted {
                at: now_ms(),
                reason,
            },
        );
        storage
            .persist(Event::new(
                id,
                WorkerEvent {
                    event: Box::new(ended),
                },
            ))
            .await?;
    }
    let chat: Vec<&Event> = events
        .iter()
        .filter(|event| inside_worker(event).is_none())
        .collect();
    let chat_start = open_run(&chat).filter(|_| session.running == Some(true));
    if (chat_start.is_none() && worker_start.is_none()) || !untouched(id) {
        return Ok(None);
    }

    let chat_unsafe = chat_start.is_some() && !safe_to_resume(&chat);
    let worker_unsafe = worker_start.is_some_and(|start| {
        // Older copies of a chat took the ids of its Worker along; that is not their own work.
        start.session_id != format!("{id}_worker")
            || !safe_to_resume(&worker)
            || !parent_allows_worker(&chat)
            || was_stopped(&chat)
    });
    // Going on means the assignment that is not accepted yet, even when a later turn of the
    // conversation was cut off. An older assignment never comes back without the user.
    let wrong_role = worker_start.is_none() && has_open_assignment(&chat);
    let run = InterruptedRun {
        session_id: id.into(),
        was_resumed: was_resumed(chat_start) || was_resumed(worker_start),
        needs_review: damaged || has_orphans || wrong_role || chat_unsafe || worker_unsafe,
    };
    let reason = "Agent process stopped while this run was active.".into();
    storage
        .persist(Event::new(
            id,
            RunInterrupted {
                at: now_ms(),
                reason,
            },
        ))
        .await?;
    Ok(Some(run))
}

fn inside_worker(event: &Event) -> Option<&Event> {
    match &event.kind {
        WorkerEvent { event } => Some(event),
        _ => None,
    }
}

/// The last start or end of a run.
fn boundary<'a>(events: &[&'a Event]) -> Option<&'a Event> {
    let mut events = events.iter().rev().copied();
    events.find(|event| {
        matches!(
            event.kind,
            SessionStarted(_) | SessionFinished { .. } | RunInterrupted { .. }
        )
    })
}

/// The start of the run that never ended.
fn open_run<'a>(events: &[&'a Event]) -> Option<&'a Event> {
    boundary(events).filter(|event| matches!(event.kind, SessionStarted(_)))
}

fn was_resumed(start: Option<&Event>) -> bool {
    start.is_some_and(|event| match &event.kind {
        SessionStarted(started) => started.resumed == Some(true),
        _ => false,
    })
}

fn was_stopped(chat: &[&Event]) -> bool {
    boundary(chat).is_some_and(|event| match &event.kind {
        SessionFinished { result } => result.stop_reason == RunStopReason::Stopped,
        _ => false,
    })
}

fn has_open_assignment(chat: &[&Event]) -> bool {
    let last = chat.iter().rev().find_map(|event| match &event.kind {
        EventKind::WorkerAcceptance { acceptance } => Some(acceptance.phase),
        _ => None,
    });
    last.is_some_and(|phase| phase != WorkerPhase::Accepted)
}
