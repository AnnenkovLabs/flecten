//! The handle of a session: takes commands in the order they come and gives their answers after
//! the events they caused.

use fl_events::{EventKind, UsagePrice};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use fl_base::{BoxFuture, Error, Result};
use fl_events::command::{RunCommand, StopMode};
use fl_events::{Command, Event, Message};
use fl_ports::{
    CommandReply, EventListener, SessionHandle, SessionOpener, SessionOptions, SessionPeek,
    SessionUpdate, SubagentHost, Subscription, TimedEvent,
};
use serde_json::Value;
use tokio::sync::oneshot;

use crate::active_run::stopped;
use crate::commands::dispatch;
use crate::dispose::dispose;
use crate::extras::RunExtras;
use crate::parts::SessionParts;
use crate::run_start::{RunRequest, start_run};
use crate::runtime::Runtime;
use crate::wake::{LateWake, Wake};

/// How many runs are remembered by the ids their clients gave them.
const RECENT_RUNS: usize = 64;

type Reply = oneshot::Sender<Result<CommandReply>>;

struct Session(Arc<Runtime>);

/// Makes a session. `team` is the journal of a reopened chat: its subagents come back from it. Must
/// be called inside the async runtime.
pub fn create_session(
    options: SessionOptions,
    team: &[Event],
    parts: SessionParts,
) -> Result<Arc<dyn SessionHandle>> {
    Ok(Arc::new(Session(Runtime::open(options, team, parts)?)))
}

/// Makes the sessions of an app.
pub struct Sessions {
    parts: SessionParts,
}

impl Sessions {
    pub fn new(parts: SessionParts) -> Self {
        Self { parts }
    }
}

impl SessionOpener for Sessions {
    fn open(
        &self,
        options: SessionOptions,
        events: Vec<TimedEvent>,
    ) -> BoxFuture<'static, Result<Arc<dyn SessionHandle>>> {
        let parts = self.parts.clone();
        Box::pin(async move {
            let team: Vec<Event> = events.into_iter().map(|entry| entry.event).collect();
            create_session(options, &team, parts)
        })
    }
}

/// The first step of a command.
fn receive(runtime: &Arc<Runtime>, command: Command, reply: Reply) {
    let options = runtime.options();
    runtime
        .intent
        .before_command(&command, options.role, runtime.state().queue.list());
    match command {
        Command::Run(command) => receive_run(runtime, *command, reply),
        command => receive_other(runtime, command, reply),
    }
}

fn receive_run(runtime: &Arc<Runtime>, command: RunCommand, reply: Reply) {
    runtime.arriving.fetch_sub(1, Ordering::AcqRel);
    let client_id = command.client_id.clone();
    {
        let mut state = runtime.state();
        if let Some(id) = &client_id {
            if state.recent_runs.contains(id) {
                let _ = reply.send(Ok(CommandReply::Duplicate));
                return;
            }
            state.recent_runs.push_back(id.clone());
            if state.recent_runs.len() > RECENT_RUNS {
                state.recent_runs.pop_front();
            }
        }
        if !command.internal {
            state.hold_queue = false;
        }
    }
    let request = RunRequest {
        extras: RunExtras::of_command(&command),
        prompt: command.prompt,
        reasoning: command.reasoning,
        session_id: command.session_id.filter(|id| !id.is_empty()),
        attachments: command.attachments.unwrap_or_default(),
    };
    start_run(
        runtime,
        request,
        Box::new(move |runtime, result| {
            // A run that never began may be sent again.
            if result.is_err()
                && let Some(id) = client_id
            {
                runtime.state().recent_runs.retain(|known| *known != id);
            }
            let _ = reply.send(result.map(|result| CommandReply::Run(Box::new(result))));
        }),
    );
}

fn receive_other(runtime: &Arc<Runtime>, command: Command, reply: Reply) {
    if let Command::Stop {
        mode,
        worker_only: false,
    } = &command
    {
        let preparing = {
            let mut state = runtime.state();
            state.hold_queue = true;
            state.preparing.clone()
        };
        if let Some(preparing) = preparing {
            preparing.abort(stopped());
        }
        if *mode != Some(StopMode::Graceful) {
            runtime.subagents.stop_all();
        }
    }
    if matches!(command, Command::QueueAdd(_)) && runtime.compaction.running() {
        runtime.state().hold_queue = false;
    }
    let session_id = runtime.state().session_id.clone();
    let subagents =
        matches!(command, Command::Status).then(|| SubagentHost::running(&runtime.subagents));
    let wake = Wake::before(runtime, &command);
    let late = LateWake::of(&command);
    let answer = dispatch(runtime, command);
    let runtime = runtime.clone();
    fl_base::task::spawn(
        "session command",
        Box::pin(async move {
            let result = answer.await;
            // Answered in a step of its own: after every event the command caused.
            runtime.post(move |runtime| {
                let result = result.map(|mut value| {
                    if let Some(session_id) = session_id.filter(|_| !value.is_null()) {
                        let wake = wake.or_else(|| late.wake(runtime));
                        if let Some(wake) = wake {
                            wake.start(runtime, &session_id);
                        }
                    }
                    runtime.publish();
                    if let (Some(running), Value::Object(status)) = (subagents, &mut value) {
                        status.insert("activeSubagents".to_owned(), running.into());
                    }
                    CommandReply::Json(value)
                });
                let _ = reply.send(result);
            });
        }),
    );
}

impl SessionHandle for Session {
    fn send(&self, command: Command) -> BoxFuture<'static, Result<CommandReply>> {
        let (reply, answer) = oneshot::channel();
        if matches!(command, Command::Run(_)) {
            self.0.arriving.fetch_add(1, Ordering::AcqRel);
        }
        self.0.post(move |runtime| receive(runtime, command, reply));
        Box::pin(async move {
            answer
                .await
                .unwrap_or_else(|_| Err(Error::internal("The session ended.")))
        })
    }

    fn subscribe(&self, listener: EventListener) -> Subscription {
        self.0.bus.subscribe(listener)
    }

    fn update(&self, change: SessionUpdate) {
        self.0.post(move |runtime| runtime.update(change));
    }

    fn is_busy(&self) -> bool {
        self.0.is_running()
    }

    fn is_running(&self) -> bool {
        self.0.is_running()
    }

    fn peek(&self) -> SessionPeek {
        self.0.peek()
    }

    fn waits_for(&self, approval_id: &str) -> bool {
        let (approvals, questions) = (self.0.approvals.pending(), self.0.questions.pending());
        approvals.iter().any(|approval| approval.id == approval_id)
            || questions.iter().any(|question| question.id == approval_id)
    }

    fn session_id(&self) -> Option<String> {
        self.0.state().session_id.clone()
    }

    fn history(&self) -> Vec<Message> {
        let history = self.0.state().history.clone();
        history.messages().to_vec()
    }

    fn account_usage(&self, receipt: Event, price: UsagePrice) {
        self.0.post(move |runtime| {
            let budget = runtime.options().task_budget.clone();
            let session = receipt.session().unwrap_or_default().to_owned();
            let view = budget.map(|budget| match &receipt.kind {
                EventKind::Usage { usage, .. } => budget.add(usage, Some(&price)),
                _ => budget.unavailable(),
            });
            runtime.emit(receipt);
            if let Some(view) = view {
                let budget = Box::new(view);
                runtime.emit(Event::new(&session, EventKind::TaskBudget { budget }));
            }
        });
    }

    fn append_history(&self, messages: Vec<Message>) {
        let history = self.0.state().history.clone();
        for message in messages {
            history.push(message);
        }
    }

    fn flush(&self) -> BoxFuture<'static, Result<()>> {
        self.0.flush()
    }

    fn settled(&self) -> BoxFuture<'static, ()> {
        let runtime = self.0.clone();
        Box::pin(async move {
            // A compaction that was just asked for counts too.
            let _ = runtime.step(|_| ()).await;
            runtime.compaction.settled().await;
        })
    }

    fn dispose(&self) -> BoxFuture<'static, ()> {
        let runtime = self.0.clone();
        Box::pin(async move {
            dispose(&runtime, false).await;
        })
    }

    fn release(&self) -> BoxFuture<'static, bool> {
        let runtime = self.0.clone();
        Box::pin(async move { dispose(&runtime, true).await })
    }
}
