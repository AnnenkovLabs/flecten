//! What the parts of a session share, and the one task that changes it.

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use fl_agent_context::ChatHistory;
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_delegation::subagents::SubagentTasks;
use fl_events::Event;
use fl_events::queue::{QueueItemMode, QueueItemState, RunQueue, SteeringController};
use fl_ports::{FileDiagnostics, SessionOptions, SessionUpdate, Terminals, ToolCalls};
use fl_prompt::goal::{GoalState, RetryPolicy};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

use crate::Emit;
use crate::active_run::ActiveRun;
use crate::approvals::{ApprovalWaiters, DEFAULT_APPROVAL_TIMEOUT};
use crate::compaction::SessionCompaction;
use crate::connector_notice::ConnectorNotices;
use crate::event_bus::EventBus;
use crate::failure::session_retry_policy;
use crate::jobs::{JobAudience, JobNotices};
use crate::kept_terminals;
use crate::parts::SessionParts;
use crate::permission_intent::SessionPermissionIntent;
use crate::persistence::SessionPersistence;
use crate::questions::QuestionWaiters;
use crate::stable_tools::StableTools;
use crate::state::StatePublisher;
use crate::tool_options::SessionReads;

type Step = Box<dyn FnOnce(&Arc<Runtime>) + Send>;

/// Work for the task of a session. The session lives until its last letter is read.
struct Letter {
    runtime: Arc<Runtime>,
    step: Step,
}

/// What only the task of the session changes, one step at a time.
#[derive(Default)]
pub(crate) struct State {
    pub active: Option<Arc<ActiveRun>>,
    /// A run reads its files and has no budget yet.
    pub starting: bool,
    /// Stops the run that is starting.
    pub preparing: Option<Abort>,
    /// The user stopped the chat, so its queue waits for them.
    pub hold_queue: bool,
    pub session_id: Option<String>,
    /// Session whose conversation `history` is.
    pub history_of: Option<String>,
    pub history: ChatHistory,
    /// Changes of the options that wait for the end of the run.
    pub deferred: Vec<SessionUpdate>,
    pub goal: Option<Arc<Mutex<GoalState>>>,
    /// Ids that clients gave their last runs.
    pub recent_runs: VecDeque<String>,
    pub queue: RunQueue,
    pub steering: SteeringController,
    pub run_task: Option<JoinHandle<()>>,
}

/// One session.
pub(crate) struct Runtime {
    pub me: Weak<Runtime>,
    letters: mpsc::UnboundedSender<Letter>,
    pub options: Mutex<Arc<SessionOptions>>,
    state: Mutex<State>,
    pub publisher: StatePublisher,
    pub persistence: SessionPersistence,
    pub bus: EventBus,
    /// Runs that were asked for and are not looked at yet.
    pub arriving: AtomicUsize,
    pub parts: SessionParts,
    pub approvals: ApprovalWaiters,
    pub questions: QuestionWaiters,
    pub compaction: SessionCompaction,
    pub calls: ToolCalls,
    pub subagents: SubagentTasks,
    pub terminals: Arc<dyn Terminals>,
    pub diagnostics: Arc<dyn FileDiagnostics>,
    pub jobs: JobNotices,
    pub intent: SessionPermissionIntent,
    pub connectors: ConnectorNotices,
    pub stable_tools: StableTools,
    pub reads: SessionReads,
    pub retry: Arc<Mutex<RetryPolicy>>,
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Runtime {
    /// `team` is the journal of a reopened chat, from which its subagents come back.
    pub fn open(options: SessionOptions, team: &[Event], parts: SessionParts) -> Result<Arc<Self>> {
        let queue = match &options.queue {
            Some(saved) => RunQueue::restore(serde_json::to_value(saved)?)?,
            None => RunQueue::new(),
        };
        let mut steering = SteeringController::new();
        for item in queue.list() {
            if item.mode == QueueItemMode::Steer && item.state == QueueItemState::Pending {
                steering.push(item);
            }
        }
        let state = State {
            session_id: options.session_id.clone(),
            queue,
            steering,
            ..State::default()
        };
        let (letters, incoming) = mpsc::unbounded_channel();
        let runtime = Arc::new_cyclic(|me| Self::build(me, letters, options, state, team, parts));
        fl_base::task::spawn("session", Box::pin(work(incoming)));
        Ok(runtime)
    }

    fn build(
        me: &Weak<Self>,
        letters: mpsc::UnboundedSender<Letter>,
        options: SessionOptions,
        state: State,
        team: &[Event],
        parts: SessionParts,
    ) -> Self {
        let emit: Emit = with(me, |runtime, event| runtime.emit(event));
        let loop_emit = with(me, |runtime, kind| {
            let owner = runtime.owner().unwrap_or_default();
            runtime.emit(Event::new(&owner, kind));
        });
        let owner = me.clone();
        let kept = options.session_id.as_deref().and_then(kept_terminals::take);
        let terminals = match kept {
            Some(kept) => {
                if let Some(settings) = &options.terminal {
                    kept.configure(settings.clone());
                }
                kept
            }
            None => (parts.terminals)(options.terminal.clone()),
        };
        let audience = JobAudience {
            emit: emit.clone(),
            session_id: Arc::new(move || owner.upgrade()?.owner()),
            on_lifecycle: options.on_terminal_lifecycle.clone(),
            role: options.role,
        };
        let (rules, limits) = (me.clone(), me.clone());
        Self {
            me: me.clone(),
            letters,
            publisher: StatePublisher::new(options.initial_phase, options.interrupted),
            persistence: SessionPersistence::new(
                options.on_event.clone(),
                options.save_queue.clone(),
                with(me, |runtime, error| runtime.lost_journal(error)),
            ),
            bus: EventBus::default(),
            arriving: AtomicUsize::new(0),
            approvals: ApprovalWaiters::new(
                emit.clone(),
                Arc::new(move || rules.upgrade()?.options().permissions.clone()),
                Arc::new(move || {
                    let options = limits.upgrade().map(|runtime| runtime.options());
                    options
                        .and_then(|options| options.approval_timeout)
                        .unwrap_or(DEFAULT_APPROVAL_TIMEOUT)
                }),
            ),
            questions: QuestionWaiters::new(emit),
            compaction: SessionCompaction::default(),
            calls: ToolCalls::default(),
            subagents: SubagentTasks::for_session(
                loop_emit,
                team,
                state.session_id.as_deref().unwrap_or_default(),
            ),
            jobs: JobNotices::new(&terminals, audience),
            terminals,
            diagnostics: match &options.diagnostics {
                Some(given) => given.clone(),
                None => (parts.diagnostics)(&options.cwd),
            },
            intent: SessionPermissionIntent::default(),
            connectors: ConnectorNotices::default(),
            stable_tools: StableTools::default(),
            reads: SessionReads::new(parts.reads.clone()),
            retry: Arc::new(Mutex::new(session_retry_policy())),
            options: Mutex::new(Arc::new(options)),
            state: Mutex::new(state),
            parts,
        }
    }

    pub fn options(&self) -> Arc<SessionOptions> {
        lock(&self.options).clone()
    }

    /// The state, for a moment.
    pub fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    /// Gives the task of the session something to do after everything before it.
    pub fn post(&self, step: impl FnOnce(&Arc<Runtime>) + Send + 'static) {
        if let Some(runtime) = self.me.upgrade() {
            let step = Box::new(step);
            let _ = self.letters.send(Letter { runtime, step });
        }
    }

    /// The same, with an answer.
    pub fn step<T: Send + 'static>(
        &self,
        step: impl FnOnce(&Arc<Runtime>) -> T + Send + 'static,
    ) -> BoxFuture<'static, Result<T>> {
        let (done, answer) = oneshot::channel();
        self.post(move |runtime| {
            let _ = done.send(step(runtime));
        });
        Box::pin(async move {
            answer
                .await
                .map_err(|_| Error::internal("The session ended."))
        })
    }
}

/// A callback that does nothing once the session is gone.
pub(crate) fn with<T: 'static>(
    runtime: &Weak<Runtime>,
    call: impl Fn(&Runtime, T) + Send + Sync + 'static,
) -> Arc<dyn Fn(T) + Send + Sync> {
    let runtime = runtime.clone();
    Arc::new(move |value| {
        if let Some(runtime) = runtime.upgrade() {
            call(&runtime, value);
        }
    })
}

/// Reads the letters of a session one by one, so nothing comes between the parts of a step.
async fn work(mut letters: mpsc::UnboundedReceiver<Letter>) {
    while let Some(Letter { runtime, step }) = letters.recv().await {
        // A listener that panics must not leave the chat without its task.
        let _ = catch_unwind(AssertUnwindSafe(|| step(&runtime)));
    }
}
