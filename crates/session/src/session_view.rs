//! What a session answers about itself without waiting.

use std::sync::atomic::Ordering;

use fl_base::Result;
use fl_base::time::now_ms;
use fl_events::job::{JobStatus, JobView};
use fl_events::queue::{QueueItem, QueueItemState};
use fl_policy::{Hold, is_held};
use fl_ports::{SessionPeek, SubagentHost};
use fl_proto::session_state::{SessionPhase, SessionState};
use serde_json::{Map, Value, json};

use crate::approvals::record::pending_record;
use crate::runtime::{Runtime, lock};
use crate::state::queued_inputs;

fn is_pending(item: &&QueueItem) -> bool {
    item.state == QueueItemState::Pending
}

impl Runtime {
    /// The background commands as they are now.
    pub fn job_views(&self) -> Vec<JobView> {
        let now = now_ms();
        let jobs = self.terminals.list_jobs();
        jobs.iter().map(|job| job.snapshot().view(now)).collect()
    }

    /// The whole state; `None` before the session has an id.
    pub fn snapshot(&self) -> Option<SessionState> {
        let running = self.busy();
        let (session_id, active, queue) = {
            let state = self.state();
            let queue = queued_inputs(state.queue.list());
            (state.session_id.clone()?, state.active.clone(), queue)
        };
        let planning = is_held(&session_id, Hold::Plan).then_some(true);
        Some(self.publisher.stamp(SessionState {
            session_id,
            epoch: String::new(),
            revision: 0,
            phase: SessionPhase::Idle,
            running,
            stop_requested: Some(active.as_ref().is_some_and(|run| run.stop_requested())),
            interrupted: false,
            turns: active.map_or(0, |run| run.turns()),
            queue,
            approvals: self.approvals.pending(),
            approval_resolutions: Some(self.approvals.resolutions()),
            questions: Some(self.questions.pending()),
            question_resolutions: Some(self.questions.resolutions()),
            planning,
            jobs: self.job_views(),
        }))
    }

    pub fn peek(&self) -> SessionPeek {
        let state = self.snapshot();
        let (turns, queue) = {
            let state = self.state();
            let turns = state.active.as_ref().map_or(0, |run| run.turns());
            (turns, state.queue.list().iter().filter(is_pending).count())
        };
        let jobs = self.job_views();
        let runs = |job: &&JobView| job.status == JobStatus::Running;
        SessionPeek {
            running: self.is_running(),
            turns,
            queue,
            approvals: self.approvals.pending().len() + self.questions.blocking_ids().len(),
            jobs: jobs.iter().filter(runs).count() + self.subagents.running(),
            state,
        }
    }

    /// Whether a run is in progress or on its way here.
    pub fn is_running(&self) -> bool {
        self.busy() || self.arriving.load(Ordering::Acquire) > 0
    }

    /// The answer of the `status` command.
    pub fn status(&self) -> Result<Value> {
        let options = self.options();
        let running = self.busy();
        let (active, current, goal, history, queue, steering) = {
            let state = self.state();
            (
                state.active.clone(),
                state.session_id.clone(),
                state.goal.clone(),
                state.history.clone(),
                json!(
                    state
                        .queue
                        .list()
                        .iter()
                        .filter(is_pending)
                        .collect::<Vec<_>>()
                ),
                state.steering.has_pending(),
            )
        };
        let session_id = active
            .as_ref()
            .map(|run| run.session_id.clone())
            .or(current);
        let mut status = Map::new();
        let mut put = |name: &str, value: Option<Value>| {
            if let Some(value) = value {
                status.insert(name.to_owned(), value);
            }
        };
        put("sessionState", self.snapshot().map(|state| json!(state)));
        put("running", Some(running.into()));
        put("sessionId", session_id.as_deref().map(Into::into));
        put(
            "turns",
            Some(active.as_ref().map_or(0, |run| run.turns()).into()),
        );
        let usage = active.as_ref().map(|run| run.usage()).unwrap_or_default();
        put("usage", Some(json!(usage)));
        put(
            "budget",
            active
                .as_ref()
                .map(|run| json!(fl_ports::RunBudget::view(&run.budget))),
        );
        put(
            "taskBudget",
            options
                .task_budget
                .as_ref()
                .map(|budget| json!(budget.view())),
        );
        put("provider", Some(options.provider_id.as_str().into()));
        put("model", Some(options.model.as_str().into()));
        put("cwd", Some(options.cwd.to_string_lossy().into()));
        let last_used = options.provider.last_used();
        put(
            "lastUsed",
            last_used.map(|(provider, model)| json!({ "provider": provider, "model": model })),
        );
        put(
            "system",
            options.prompt_stamp.as_deref().map(|stamp| json!(stamp)),
        );
        put("goal", goal.map(|goal| json!(lock(&goal).snapshot())));
        let reading = self
            .compaction
            .reading(&options, session_id.as_deref(), &history);
        put("context", reading.map(|reading| json!(reading)));
        put("queue", Some(queue));
        put("steering", Some(steering.into()));
        // The rules are shared by every task; this one tells only what it waits for itself.
        let own = self.approvals.pending();
        let waiting = options.permissions.as_ref().map(|rules| rules.pending());
        let mut waiting = waiting.unwrap_or_default();
        waiting.retain(|entry| own.iter().any(|approval| approval.id == entry.id));
        put(
            "approvals",
            Some(waiting.iter().map(pending_record).collect()),
        );
        put("calls", Some(json!(self.calls.running())));
        put("jobs", Some(json!(self.job_views())));
        Ok(Value::Object(status))
    }
}
