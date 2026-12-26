//! The bar of a task: one estimate per assignment. The Worker may live through many wakes of the
//! Talker and several reviews of one task.

use std::collections::HashSet;

use fl_base::hash::uuid;
use fl_base::time::now_ms;
use fl_delegation::progress::{
    ActivityHistory, OpenModelStream, ProgressObservation as Seen, ProgressProbe, TaskGate,
    TaskOutcome, TaskProgressEstimator, session_evidence,
};
use fl_events::{Event, EventKind, RunResult, RunStopReason};
use fl_ports::ProbeInput;
use fl_proto::actor::Actor;
use fl_proto::task_progress::{
    TaskAttentionKind, TaskEstimate, TaskProgress, TaskProgressStatus, TaskUnit,
};
use fl_proto::worker_assignment::{CriterionStatus, WorkerAcceptance, WorkerPhase};
use fl_proto_services::twin::TwinPhase;
use fl_proto_services::twin_activity::TwinActivityState;
use indexmap::IndexMap;

use crate::twin::ReviewOutcome;

/// Whose work a tracker follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TrackedWork {
    /// Every run of a chat without a Worker is a task.
    Single,
    /// A task is an assignment of the Worker.
    Worker,
}

pub(crate) struct TaskTracker {
    work: TrackedWork,
    /// Snapshots for the chat, oldest first.
    shown: Vec<Event>,
    open: OpenModelStream,
    history: ActivityHistory,
    last: Option<(String, TaskProgress)>,
    task: Option<Task>,
    /// Twin takes his last look; an accepted result of the Worker waits in `accepted` for him.
    looking: bool,
    accepted: Option<TaskOutcome>,
    /// The run in progress is one of the user.
    counts: bool,
    /// A finished run that waits for its review.
    pending: Option<RunResult>,
}

struct Task {
    session_id: String,
    estimator: TaskProgressEstimator,
    probe: ProgressProbe,
    /// Revision of the acceptance.
    revision: u64,
    /// What the task waits for the user with, by its id.
    waits: IndexMap<String, TaskAttentionKind>,
    /// Shell commands that no edit made stale since they started.
    shell: HashSet<String>,
}

impl TaskTracker {
    pub fn new(work: TrackedWork, events: &[Event], open: OpenModelStream) -> Self {
        let mut history = ActivityHistory::default();
        let mut last = None;
        for event in events {
            if let EventKind::TaskProgress { progress } = &event.kind {
                history.record(progress);
                last = Some((event.session_id.clone(), (**progress).clone()));
            }
        }
        Self {
            work,
            shown: Vec::new(),
            open,
            history,
            last,
            task: None,
            looking: false,
            accepted: None,
            counts: false,
            pending: None,
        }
    }

    /// The new snapshots, which the chat still has to tell.
    pub fn take_shown(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.shown)
    }

    /// Asks the model how far the task is, when it is time to. `accept` is called later with the
    /// answer, for [`TaskTracker::estimate`].
    pub fn probe(&self, input: ProbeInput, accept: Box<dyn FnOnce(Estimated) + Send>) {
        let Some(task) = &self.task else {
            return;
        };
        let progress = task.estimator.progress();
        let (task_id, rounds) = (progress.task_id.clone(), progress.rounds);
        let accept = Box::new(move |estimate| {
            accept(Estimated {
                task_id,
                rounds,
                estimate,
            });
        });
        task.probe.sample(input, progress, accept);
    }

    /// Takes in an answer to `probe`, unless the work went on too far since the question.
    pub fn estimate(&mut self, answer: &Estimated) {
        let fresh = self.task.as_ref().is_some_and(|task| {
            let now = task.estimator.progress();
            now.task_id == answer.task_id && now.rounds <= answer.rounds + 1
        });
        if fresh {
            self.observe(Seen::Estimate {
                percent: answer.estimate.percent,
                confidence: answer.estimate.confidence,
            });
        }
    }

    pub fn note(&mut self, event: &Event) {
        if self.work == TrackedWork::Worker {
            match &event.kind {
                EventKind::WorkerAcceptance { acceptance } => {
                    self.acceptance(&event.session_id, acceptance);
                }
                EventKind::WorkerEvent { event } => self.follow(event),
                EventKind::TwinActivity { activity } if activity.phase == TwinPhase::Final => {
                    self.twin_final(activity.state);
                }
                _ => {}
            }
            return;
        }
        match &event.kind {
            EventKind::WorkerEvent { .. } => {}
            EventKind::SessionStarted(started) => {
                self.counts = started.internal != Some(true);
                if started.actor == Some(Actor::Twin)
                    && let Some(task) = &self.task
                {
                    task.probe.note(&event.kind);
                    self.pending = None;
                    self.observe(REVISING);
                    return;
                }
                self.finish(TaskOutcome::Stopped);
                if !self.counts {
                    return;
                }
                let goes_on = started.resumed == Some(true) || started.continuation == Some(true);
                let prior = self.last.take().filter(|(session_id, progress)| {
                    goes_on
                        && *session_id == event.session_id
                        && progress.status != TaskProgressStatus::Complete
                });
                match prior {
                    Some((_, prior)) => {
                        let task_id = prior.task_id.clone();
                        self.start(&event.session_id, &task_id, Some(&prior));
                    }
                    None => self.start(&event.session_id, &uuid(), None),
                }
            }
            _ if !self.counts => {}
            EventKind::SessionFinished { result } => {
                self.counts = false;
                match result.stop_reason {
                    RunStopReason::Stopped => self.finish(TaskOutcome::Stopped),
                    RunStopReason::Done | RunStopReason::End if self.task.is_some() => {
                        self.pending = Some((**result).clone());
                        self.observe(Seen::Claimed);
                    }
                    _ => self.finish(TaskOutcome::Failed),
                }
            }
            _ => self.follow(event),
        }
    }

    /// The review of a finished run ended. A late one says nothing about a newer run.
    pub fn reviewed(&mut self, result: &RunResult, outcome: ReviewOutcome) {
        if self.pending.as_ref() != Some(result) || outcome == ReviewOutcome::Revise {
            return;
        }
        if outcome == ReviewOutcome::Pass {
            self.gate(TaskGate::Review, true);
        }
        self.finish(match outcome {
            ReviewOutcome::Cancelled => TaskOutcome::Stopped,
            _ if result.pass => TaskOutcome::Approved,
            _ => TaskOutcome::Unconfirmed,
        });
    }

    /// Nobody will review the finished run any more.
    pub fn stop_review(&mut self) {
        if self.pending.is_some() {
            self.finish(TaskOutcome::Stopped);
        }
    }

    /// The result of the Worker stands without Twin, but only he closes the last gate.
    fn twin_final(&mut self, state: TwinActivityState) {
        self.looking = state == TwinActivityState::Running;
        if self.looking {
            return;
        }
        if state == TwinActivityState::Pass {
            self.gate(TaskGate::Review, true);
        }
        if let Some(outcome) = self.accepted.take() {
            self.finish(if state == TwinActivityState::Revise {
                TaskOutcome::Unconfirmed
            } else {
                outcome
            });
        }
    }

    fn acceptance(&mut self, session_id: &str, state: &WorkerAcceptance) {
        let is_current = |task: &Task| task.estimator.progress().task_id == state.task_id;
        if state.phase == WorkerPhase::Running {
            match &mut self.task {
                Some(task) if is_current(task) => {
                    if state.revision > task.revision {
                        task.shell.clear();
                        task.revision = state.revision;
                        self.observe(REVISING);
                    }
                }
                _ => {
                    self.finish(TaskOutcome::Stopped);
                    let prior = self.last.take().map(|(_, progress)| progress);
                    let prior = prior.filter(|prior| prior.task_id == state.task_id);
                    if let Some(done) = &prior
                        && done.status == TaskProgressStatus::Complete
                    {
                        self.last = prior.map(|prior| (session_id.to_owned(), prior));
                        return;
                    }
                    self.start(session_id, &state.task_id, prior.as_ref());
                }
            }
            if let Some(task) = &mut self.task {
                task.revision = state.revision;
            }
        }
        let current = self.task.as_ref();
        if !current.is_some_and(|task| is_current(task) && task.revision == state.revision) {
            return;
        }
        let met = |status| status == CriterionStatus::Met;
        let done = state
            .criteria
            .iter()
            .filter(|item| met(item.status))
            .count();
        let total = state.criteria.len();
        if state.phase == WorkerPhase::Running && !state.legacy && total > 1 {
            self.observe(Seen::Planned {
                completed: done as u64,
                remaining: (total - done) as u64,
                step: None,
                unit: TaskUnit::Criteria,
            });
        }
        self.gate(TaskGate::Criteria, done == total);
        match state.phase {
            WorkerPhase::Reviewing => self.observe(Seen::Claimed),
            WorkerPhase::Accepted => {
                let outcome = if done == total {
                    TaskOutcome::Approved
                } else {
                    TaskOutcome::Unconfirmed
                };
                if self.looking {
                    self.accepted = Some(outcome);
                } else {
                    self.finish(outcome);
                }
            }
            WorkerPhase::Unconfirmed => self.finish(TaskOutcome::Unconfirmed),
            WorkerPhase::Stopped => self.finish(TaskOutcome::Stopped),
            WorkerPhase::Error => self.finish(TaskOutcome::Failed),
            _ => {}
        }
    }

    /// Takes in an event of the session that works.
    fn follow(&mut self, event: &Event) {
        let Some(task) = &mut self.task else {
            return;
        };
        if matches!(event.kind, EventKind::SessionFinished { .. }) {
            task.probe.cancel();
        }
        task.probe.note(&event.kind);
        let leaf = match &event.kind {
            EventKind::SubagentEvent { event, .. } => &event.kind,
            kind => kind,
        };
        match leaf {
            EventKind::ApprovalRequested { approval } => {
                task.waits
                    .insert(approval.id.clone(), TaskAttentionKind::Approval);
                return self.waiting();
            }
            EventKind::QuestionRequested { question } => {
                if question.background != Some(true) {
                    task.waits
                        .insert(question.id.clone(), TaskAttentionKind::Question);
                    self.waiting();
                }
                return;
            }
            EventKind::ApprovalResolved { id, .. } => {
                if task.waits.shift_remove(id).is_some() {
                    self.waiting();
                }
                return;
            }
            EventKind::QuestionResolved { resolution } => {
                if task.waits.shift_remove(&resolution.id).is_some() {
                    self.waiting();
                }
                return;
            }
            _ => {}
        }
        let seen = session_evidence(&event.kind);
        match &event.kind {
            EventKind::SteerApplied(_) if self.work == TrackedWork::Single => {
                task.shell.clear();
                self.observe(REVISING);
            }
            EventKind::ToolStarted { call } if matches!(&*call.name, "bash" | "terminal") => {
                task.shell.insert(call.id.clone());
            }
            EventKind::ToolFinished { call, .. } => {
                // A command that ran while another tool edited a file proves nothing of that edit.
                let is_fresh = task.shell.remove(&call.id);
                if !is_fresh && seen == Some(Seen::Checked { passed: true }) {
                    return;
                }
            }
            _ => {}
        }
        let Some(seen) = seen else {
            return;
        };
        if matches!(seen, Seen::Edited { .. } | Seen::Reopened { .. })
            && let Some(task) = &mut self.task
        {
            task.shell.clear();
        }
        self.observe(seen);
    }

    fn waiting(&mut self) {
        let Some(task) = &self.task else {
            return;
        };
        let kind = task.waits.values().next().copied();
        self.observe(kind.map_or(Seen::Resumed, |kind| Seen::Waiting { kind }));
    }

    fn gate(&mut self, gate: TaskGate, passed: bool) {
        self.observe(Seen::Gate { gate, passed });
    }

    fn start(&mut self, session_id: &str, id: &str, prior: Option<&TaskProgress>) {
        let scale = self.history.scale();
        let task = Task {
            session_id: session_id.to_owned(),
            estimator: TaskProgressEstimator::new(id, now_ms(), prior, scale),
            probe: ProgressProbe::new(self.open.clone()),
            revision: 0,
            waits: IndexMap::new(),
            shell: HashSet::new(),
        };
        let progress = task.estimator.progress().clone();
        self.task = Some(task);
        self.send(progress);
    }

    /// Ends the task, if there is one.
    fn finish(&mut self, outcome: TaskOutcome) {
        self.observe(Seen::Settled { outcome });
        self.task = None;
        self.pending = None;
        self.accepted = None;
    }

    fn observe(&mut self, seen: Seen) {
        let Some(task) = &mut self.task else {
            return;
        };
        if matches!(
            seen,
            Seen::Settled { .. }
                | Seen::Reopened { .. }
                | Seen::Claimed
                | Seen::Waiting { .. }
                | Seen::Attention { .. }
        ) {
            task.probe.cancel();
        }
        if let Some(progress) = task.estimator.observe(seen, now_ms()).cloned() {
            self.send(progress);
        }
    }

    fn send(&mut self, progress: TaskProgress) {
        let Some(task) = &self.task else {
            return;
        };
        let session_id = task.session_id.clone();
        self.history.record(&progress);
        let shown = Box::new(progress.clone());
        let event = Event::new(&session_id, EventKind::TaskProgress { progress: shown });
        self.last = Some((session_id, progress));
        self.shown.push(event);
    }
}

const REVISING: Seen = Seen::Reopened {
    reason: TaskAttentionKind::Revising,
};

/// What the model thinks of a task, with where the task stood at the question.
pub(crate) struct Estimated {
    task_id: String,
    rounds: u64,
    estimate: TaskEstimate,
}
