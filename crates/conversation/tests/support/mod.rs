//! A project with scripted models of a Talker and a Worker, a small loop and tools under control of
//! the test. Every chat is opened the way the app opens it.

mod agent_loop;
#[path = "../../../agent-services/tests/support.rs"]
#[allow(dead_code)]
mod app;
#[path = "../../../session/tests/support/jobs.rs"]
#[allow(dead_code)]
mod jobs;
#[path = "../../../session/tests/support/model.rs"]
#[allow(dead_code)]
mod model;
#[path = "../../../session/tests/support/parts.rs"]
mod parts;
mod talking;
#[path = "../../../delegation/tests/support.rs"]
#[allow(dead_code)]
mod team;
mod twin;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use fl_agent_services::{MakeProvider, PromptStability, SessionModels};
use fl_app_config::ChatSandboxes;
use fl_base::testing::{TempDir, temp_dir};
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_config::HarnessConfig;
use fl_conversation::{ChatOpener, ChatParts, QuestionTurn};
use fl_events::command::{RunCommand, StopMode};
use fl_events::event::RunRole;
use fl_events::provider::{ModelEvent, ModelRequest};
use fl_events::{Command, Event, EventKind, RunResult, ToolResult, Usage};
use fl_ports::testing::{FakeTool, session_options, tool_limits};
use fl_ports::{
    CommandReply, ModelProvider, SessionHandle, SessionOptions, Subscription, Tool, Twin,
};
use fl_prompt::PromptSection;
use fl_proto::model_choice::ModelChoice;
use fl_proto::task_progress::TaskProgress;
use fl_proto::worker_assignment::WorkerAcceptance;
use fl_store::events::{ReplayEvent, replay_messages};
use fl_tools_session::{Registry, RegistryOptions};
use futures_util::StreamExt;
use serde_json::{Value, json};

pub use agent_loop::agent_loop;
pub use app::Logs;
pub use jobs::Jobs;
pub use model::{Model, Turn, call, said, text};
pub use talking::{command, talking};
pub use team::{answer, child, runtime};
pub use twin::{Watcher, decision};

/// Opens once and stays open.
pub type Gate = Abort;

pub const QUESTION: &str = "# Answer a Worker question";

pub fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

/// An answer that ends the task.
pub fn summary(content: &str) -> Turn {
    text(&format!("<summary>{content}</summary>"))
}

/// A model that plays its turns in order and fails past the last one.
pub fn script(turns: Vec<Turn>) -> Arc<Model> {
    let turns = Mutex::new(turns.into_iter());
    Model::new(move |_, _, _| {
        let turn = lock(&turns).next();
        Box::pin(async move { turn.ok_or_else(|| Error::internal("The script is over.")) })
    })
}

/// The same for a Worker, who takes longer than the Talker does to say that the work began.
pub fn work(turns: Vec<Turn>) -> Arc<Model> {
    let turns = Mutex::new(turns.into_iter());
    Model::new(move |_, _, _| {
        let turn = lock(&turns).next();
        Box::pin(async move {
            tokio::time::sleep(Duration::from_millis(60)).await;
            turn.ok_or_else(|| Error::internal("The script is over."))
        })
    })
}

/// A script whose answers wait until the gate opens or the run is stopped.
pub fn held_script(gate: &Gate, turns: Vec<Turn>) -> Arc<Model> {
    let (gate, turns) = (gate.clone(), Mutex::new(turns.into_iter()));
    Model::new(move |_, _, signal| {
        let (gate, turn) = (gate.clone(), lock(&turns).next());
        Box::pin(async move {
            tokio::select! {
                _ = gate.cancelled() => {}
                reason = signal.cancelled() => return Err(reason),
            }
            turn.ok_or_else(|| Error::internal("The script is over."))
        })
    })
}

/// Hands work to the Worker.
pub fn start(task: &str) -> Turn {
    call(
        "start",
        "worker",
        json!({ "operation": "start", "task": task }),
    )
}

/// A tool of one role whose calls wait for a gate.
pub fn gated_tool(name: &str, gate: &Gate, role: RunRole) -> Arc<dyn Tool> {
    let gate = gate.clone();
    let mut tool = FakeTool::new(name, "");
    tool.spec.roles = vec![role];
    tool.answer = Arc::new(move |_, context| {
        let gate = gate.clone();
        Box::pin(async move {
            tokio::select! {
                _ = gate.cancelled() => Ok(ToolResult::ok("released".to_owned())),
                reason = context.signal.cancelled() => Err(reason),
            }
        })
    });
    Arc::new(tool)
}

fn talker_choice() -> ModelChoice {
    serde_json::from_value(json!({ "provider": "local", "model": "cheap" })).expect("a choice")
}

/// What the chats of a project are opened with.
pub struct Project {
    pub dir: TempDir,
    pub config: Arc<Mutex<Arc<HarnessConfig>>>,
    pub logs: Arc<Logs>,
    pub options: Arc<Mutex<SessionOptions>>,
    pub opener: ChatOpener,
}

impl Project {
    /// A project whose chats have a Talker and a Worker.
    pub fn new(talker: &Arc<Model>, worker: &Arc<Model>, tools: Vec<Arc<dyn Tool>>) -> Self {
        let dir = temp_dir();
        let mut config = app::config();
        config.conversation.talker = Some(talker_choice());
        let config = Arc::new(Mutex::new(Arc::new(config)));
        let now = config.clone();
        let current: fl_agent_services::ConfigSource = Arc::new(move || lock(&now).clone());

        let logs = Arc::new(Logs::default());
        let registry = Registry::new(tools, RegistryOptions::new(tool_limits()));
        let mut options = session_options(&dir, worker.clone(), registry);
        "local".clone_into(&mut options.provider_id);
        "main".clone_into(&mut options.model);
        let written = logs.clone();
        options.on_event = Some(Arc::new(move |event| {
            lock(&written.0).push(event);
            Box::pin(async { Ok(()) })
        }));
        let read = logs.clone();
        options.load_history = Some(Arc::new(move |id| {
            let events = lock(&read.0).clone().into_iter();
            let events = events.filter(|event| event.session_id == id);
            let events = events
                .zip(0..)
                .map(|(event, seq)| ReplayEvent { seq, event });
            let messages = replay_messages(events.collect()).messages;
            Box::pin(async move { Ok(messages) })
        }));
        let options = Arc::new(Mutex::new(options));
        let base = options.clone();

        let (talker, worker) = (talker.clone(), worker.clone());
        let make_provider: MakeProvider = Arc::new(move |config, _| {
            let model = if config.model == "cheap" {
                &talker
            } else {
                &worker
            };
            Ok(model.clone() as Arc<dyn ModelProvider>)
        });
        let jobs = Arc::new(Jobs::default());
        let mut session = parts::parts(&jobs);
        session.run_agent = Arc::new(|agent| Box::pin(agent_loop(agent)));
        let opener = ChatOpener {
            lines: None,
            logs: logs.clone(),
            models: SessionModels::new(logs.clone(), current.clone()),
            options: Arc::new(move |id| SessionOptions {
                session_id: id.map(str::to_owned),
                ..lock(&base).clone()
            }),
            twin: None,
            project_root: None,
            stability: Arc::new(Mutex::new(PromptStability::new(None))),
            config: current,
            sections: Arc::new(|| vec![PromptSection::from("SHARED_SECTION".to_owned())]),
            repo_map: Arc::new(|| false),
            symbols: None,
            sandboxes: Arc::new(ChatSandboxes::default()),
            assert_stays: Arc::new(|_, _| Ok(())),
            moved_notice: Arc::new(|_, _, _| Ok(None)),
            make_provider,
            read_tool: Arc::new(|_| Arc::new(FakeTool::new("read", "read"))),
            module_inspection: Arc::new(|| None),
            parts: ChatParts {
                session,
                mark_delegation: Arc::new(|_| None),
                open_model_stream: Arc::new(|provider, request, signal, _| {
                    provider.stream(request, signal, None)
                }),
                ask_model: Arc::new(|turn| Box::pin(ask_model(turn))),
            },
        };
        Self {
            dir,
            config,
            logs,
            options,
            opener,
        }
    }

    /// A project whose chats have one agent.
    pub fn single(model: &Arc<Model>, tools: Vec<Arc<dyn Tool>>) -> Self {
        let project = Self::new(model, model, tools);
        project.configure(|config| config.conversation.enabled = false);
        project
    }

    pub fn with_twin(mut self, twin: &Arc<Watcher>) -> Self {
        self.opener.twin = Some(twin.clone() as Arc<dyn Twin>);
        self
    }

    pub fn configure(&self, change: impl FnOnce(&mut HarnessConfig)) {
        let mut config = lock(&self.config);
        change(Arc::make_mut(&mut config));
    }

    /// Opens the chat `chat` from its journal.
    pub async fn open(self) -> Chat {
        self.open_as("chat").await
    }

    pub async fn open_as(self, id: &str) -> Chat {
        let opener = Arc::new(self.opener);
        let session = opener.open(Some(id)).await.expect("a chat");
        Chat::listen(session, self.logs, self.dir)
    }
}

async fn ask_model(turn: QuestionTurn) -> Result<Option<String>> {
    let request = ModelRequest {
        system: turn.system,
        messages: turn.messages.into(),
        max_tokens: turn.max_tokens,
        ..ModelRequest::default()
    };
    let mut stream = turn.options.provider.stream(request, turn.signal, None);
    let mut answer = String::new();
    while let Some(event) = stream.next().await {
        match event? {
            ModelEvent::Text { delta } => answer.push_str(&delta),
            ModelEvent::Usage { usage, .. } => (turn.emit)(EventKind::Usage {
                usage,
                purpose: None,
                provider: None,
                model: None,
                duration_ms: None,
            }),
            _ => {}
        }
    }
    Ok(Some(answer))
}

pub fn usage(input: f64, output: f64) -> ModelEvent {
    cached(input, 0.0, output)
}

/// The same for an input whose beginning the provider knew.
pub fn cached(input: f64, cached: f64, output: f64) -> ModelEvent {
    ModelEvent::Usage {
        provider: None,
        model: None,
        attempt_id: None,
        usage: serde_json::from_value::<Usage>(
            json!({ "input": input, "output": output, "cached": cached }),
        )
        .expect("usage"),
    }
}

/// An open chat with everything it said.
pub struct Chat {
    pub session: Arc<dyn SessionHandle>,
    pub logs: Arc<Logs>,
    pub dir: TempDir,
    events: Arc<Mutex<Vec<Event>>>,
    _listening: Subscription,
}

impl Chat {
    pub fn listen(session: Arc<dyn SessionHandle>, logs: Arc<Logs>, dir: TempDir) -> Self {
        let events = Arc::<Mutex<Vec<Event>>>::default();
        let heard = events.clone();
        let listening = session.subscribe(Arc::new(move |event: &Event| {
            lock(&heard).push(event.clone());
        }));
        Self {
            session,
            logs,
            dir,
            events,
            _listening: listening,
        }
    }

    /// Starts a run at once; the future is its end.
    pub fn start(&self, run: RunCommand) -> BoxFuture<'static, Result<CommandReply>> {
        self.session.send(Command::Run(Box::new(RunCommand {
            session_id: self.session.session_id(),
            ..run
        })))
    }

    pub async fn run(&self, prompt: &str) -> RunResult {
        let run = RunCommand {
            prompt: prompt.to_owned(),
            ..RunCommand::default()
        };
        let reply = self.start(run).await.expect("a run");
        reply.into_run().expect("the end of a run")
    }

    /// Any command but a run.
    pub async fn send(&self, command: Command) -> Result<Value> {
        self.session.send(command).await?.into_json()
    }

    pub async fn status(&self) -> Value {
        self.send(Command::Status).await.expect("a status")
    }

    pub async fn stop(&self, worker_only: bool) {
        let stop = Command::Stop {
            mode: Some(StopMode::Force),
            worker_only,
        };
        self.send(stop).await.expect("a stop");
    }

    pub fn events(&self) -> Vec<Event> {
        lock(&self.events).clone()
    }

    /// Events of the chat with this name.
    pub fn named(&self, name: &str) -> Vec<EventKind> {
        let events = self.events().into_iter().map(|event| event.kind);
        events.filter(|kind| kind.name() == name).collect()
    }

    /// Events of the Worker with this name.
    pub fn worker(&self, name: &str) -> Vec<EventKind> {
        let own = self
            .events()
            .into_iter()
            .filter_map(|event| match event.kind {
                EventKind::WorkerEvent { event } => Some(event.kind),
                _ => None,
            });
        own.filter(|kind| kind.name() == name).collect()
    }

    /// Texts the chat showed.
    pub fn texts(&self) -> Vec<String> {
        let text = |kind| match kind {
            EventKind::MessageFinished(message) => message.text,
            _ => String::new(),
        };
        self.named("message.finished")
            .into_iter()
            .map(text)
            .collect()
    }

    /// Whether the user got a final answer.
    pub fn is_complete(&self) -> bool {
        let messages = self.named("message.finished");
        messages.iter().any(|kind| match kind {
            EventKind::MessageFinished(message) => message.complete == Some(true),
            _ => false,
        })
    }

    pub fn acceptance(&self) -> Option<WorkerAcceptance> {
        let last = self.named("worker.acceptance").pop()?;
        match last {
            EventKind::WorkerAcceptance { acceptance } => Some(*acceptance),
            _ => None,
        }
    }

    pub fn phase(&self) -> &'static str {
        self.acceptance().map_or("", |state| state.phase.as_str())
    }

    pub fn progress(&self) -> Vec<TaskProgress> {
        let shown = self.named("task.progress").into_iter();
        let shown = shown.filter_map(|kind| match kind {
            EventKind::TaskProgress { progress } => Some(*progress),
            _ => None,
        });
        shown.collect()
    }

    /// Results of the calls of a tool, oldest first.
    pub fn results(&self, events: Vec<EventKind>, tool: &str) -> Vec<ToolResult> {
        let results = events.into_iter().filter_map(|kind| match kind {
            EventKind::ToolFinished { call, result } if call.name == tool => Some(*result),
            _ => None,
        });
        results.collect()
    }

    /// Closes the chat and opens it again from its journal with other models.
    pub async fn reopen(self, talker: &Arc<Model>, worker: &Arc<Model>) -> Self {
        self.session.flush().await.expect("a journal");
        self.session.dispose().await;
        let mut project = Project::new(talker, worker, Vec::new());
        let written = lock(&self.logs.0).clone();
        lock(&project.logs.0).extend(written);
        project.dir = self.dir;
        let options = &project.options;
        lock(options).cwd = project.dir.to_path_buf();
        project.open().await
    }
}

/// Waits until something is true, a few seconds at most.
pub async fn until(what: &str, ready: impl Fn() -> bool) {
    for _ in 0..2500 {
        if ready() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    panic!("it never happened: {what}");
}

/// Everything a request says, as text.
pub fn heard(request: &ModelRequest) -> String {
    let messages = request.messages.iter().map(said);
    messages.collect::<Vec<_>>().join("\n---\n")
}

/// Names of the tools a request offers.
pub fn offered(request: &ModelRequest) -> Vec<String> {
    request.tools.iter().map(|tool| tool.name.clone()).collect()
}

/// A tool that only one role may use.
pub fn tool_of(name: &str, roles: &[RunRole]) -> Arc<dyn Tool> {
    let mut tool = FakeTool::new(name, name);
    tool.spec.roles = roles.to_vec();
    Arc::new(tool)
}

/// A switch for closures of the app.
#[derive(Clone, Default)]
pub struct Switch(Arc<AtomicBool>);

impl Switch {
    pub fn set(&self, on: bool) {
        self.0.store(on, Ordering::SeqCst);
    }

    pub fn is_on(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}
