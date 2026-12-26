//! Whether an interrupted run may go on without the user. A crash is no permission to repeat a
//! call, and what is unclear counts against it.

use std::collections::HashSet;

use fl_events::event::SessionStarted;
use fl_events::{Event, EventKind};
use fl_proto::actor::is_human;
use fl_proto::question::QuestionStatus;
use fl_proto::session_state::{
    ApprovalChoice, ApprovalResolver, JobStatus, SessionPhase, SessionState,
};
use fl_proto::worker_assignment::WorkerPhase;
use serde_json::Value;

use super::remote_job::RemoteJob;

/// Ends of a turn after which the model was asked again. Any other is no sign of that.
const CONTINUING_TURNS: [&str; 9] = [
    "tool_use",
    "steer",
    "continue_goal",
    "continue_length",
    "continue_empty",
    "continue_protocol",
    "completion_deferred",
    "critic_repair",
    "page_incomplete",
];

fn waits_for_user(state: &SessionState) -> bool {
    !state.approvals.is_empty()
        || state
            .questions
            .as_ref()
            .is_some_and(|list| !list.is_empty())
}

/// The Worker can outlive a run of its chat, but never its stop, its budget or its end.
pub(super) fn parent_allows_worker(chat: &[&Event]) -> bool {
    let (mut assignment, mut budget, mut state) = (None, None, None);
    for event in chat {
        match &event.kind {
            EventKind::WorkerAcceptance { acceptance } => assignment = Some(acceptance.phase),
            EventKind::TaskBudget { budget: now } => budget = Some(now),
            EventKind::SessionState { state: now } => state = Some(now),
            _ => {}
        }
    }
    !matches!(
        assignment,
        Some(WorkerPhase::Stopped | WorkerPhase::Accepted)
    ) && budget.is_none_or(|budget| budget.exceeded.is_none())
        && state.is_none_or(|state| state.stop_requested != Some(true) && !waits_for_user(state))
}

/// Looks at the last run of one role. Each role has its own journal, with its own ids and ends.
pub(super) fn safe_to_resume(events: &[&Event]) -> bool {
    let start = events
        .iter()
        .rposition(|event| matches!(event.kind, EventKind::SessionStarted(_)));
    let Some(start) = start else {
        return false;
    };
    if !matches!(&events[start].kind, EventKind::SessionStarted(started) if is_own_run(started)) {
        return false;
    }
    let run = &events[start + 1..];
    let turn = run.iter().rev().find_map(|event| match &event.kind {
        EventKind::TurnStarted { .. } => Some(true),
        EventKind::TurnFinished { reason, .. } => Some(CONTINUING_TURNS.contains(&reason.as_str())),
        _ => None,
    });
    let mut open = OpenWork::default();
    turn != Some(false) && run.iter().all(|event| open.note(event)) && open.is_empty()
}

fn is_own_run(started: &SessionStarted) -> bool {
    let set = |flag: Option<bool>| flag == Some(true);
    !set(started.resumed) && !set(started.internal) && is_human(started.actor)
}

/// Calls, questions and jobs without an end.
#[derive(Default)]
struct OpenWork<'a> {
    calls: HashSet<&'a str>,
    approvals: HashSet<&'a str>,
    questions: HashSet<&'a str>,
    jobs: HashSet<&'a str>,
    remote: HashSet<String>,
    /// The model said that the work is done. Work that was sent back begins a new turn.
    completed: bool,
    state: Option<&'a SessionState>,
}

impl<'a> OpenWork<'a> {
    /// False when the run ended here, or in a way that only the user can judge.
    fn note(&mut self, event: &'a Event) -> bool {
        match &event.kind {
            EventKind::SessionFinished { .. }
            | EventKind::RunInterrupted { .. }
            | EventKind::Error(_) => return false,
            EventKind::SessionState { state } => {
                self.state = Some(state);
                return state.stop_requested != Some(true)
                    && !matches!(state.phase, SessionPhase::Stopped | SessionPhase::Failed);
            }
            EventKind::WorkerAcceptance { acceptance } => {
                return acceptance.phase != WorkerPhase::Stopped;
            }
            EventKind::Budget { budget } | EventKind::TaskBudget { budget } => {
                return budget.exceeded.is_none();
            }
            EventKind::TurnStarted { .. } => self.completed = false,
            EventKind::MessageFinished(message) => {
                self.completed = message.complete == Some(true);
                self.calls
                    .extend(message.tool_calls.iter().map(|call| call.id.as_str()));
            }
            EventKind::ToolStarted { call } => {
                self.calls.insert(&call.id);
            }
            EventKind::ToolFinished { call, result } => {
                self.calls.remove(call.id.as_str());
                return self.note_remote(result.data.as_ref());
            }
            EventKind::ApprovalRequested { approval } => {
                self.approvals.insert(&approval.id);
            }
            EventKind::ApprovalResolved { id, choice, by, .. } => {
                self.approvals.remove(id.as_str());
                return *choice != ApprovalChoice::Deny && *by != ApprovalResolver::Aborted;
            }
            EventKind::QuestionRequested { question } => {
                self.questions.insert(&question.id);
            }
            EventKind::QuestionResolved { resolution } => {
                self.questions.remove(resolution.id.as_str());
                return resolution.status == QuestionStatus::Answered;
            }
            EventKind::JobStarted { job } => {
                self.jobs.insert(&job.id);
            }
            EventKind::JobFinished { job, .. } => {
                self.jobs.remove(job.id.as_str());
            }
            _ => {}
        }
        true
    }

    fn note_remote(&mut self, data: Option<&Value>) -> bool {
        let Some(data) = data.filter(|data| data["kind"] == "remote_job") else {
            return true;
        };
        let Some(job) = RemoteJob::read(&data["job"]) else {
            return false;
        };
        if job.may_run {
            self.remote.insert(job.id);
        } else {
            self.remote.remove(&job.id);
        }
        true
    }

    fn is_empty(&self) -> bool {
        let at_work = |state: &SessionState| {
            waits_for_user(state)
                || state
                    .jobs
                    .iter()
                    .any(|job| job.status == JobStatus::Running)
        };
        !self.completed
            && self.calls.is_empty()
            && self.approvals.is_empty()
            && self.questions.is_empty()
            && self.jobs.is_empty()
            && self.remote.is_empty()
            && !self.state.is_some_and(at_work)
    }
}
