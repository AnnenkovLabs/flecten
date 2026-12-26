//! A chat with a scripted model, a small loop and background commands under control of the test.

mod agent_loop;
mod jobs;
mod model;
mod parts;
mod registry;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use fl_base::testing::{TempDir, temp_dir};
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_events::command::{QueueAdd, RunCommand, StopMode};
use fl_events::queue::QueueItemMode;
use fl_events::{Command, Event, EventKind, RunResult};
use fl_ports::testing::session_options;
use fl_ports::{CommandReply, SessionHandle, SessionOptions, Subscription, Tool};
use fl_session::{SessionParts, create_session};
use serde_json::Value;

pub use agent_loop::agent_loop;
pub use jobs::Jobs;
pub use model::{Model, call, said, text};
pub use parts::{Hooks, parts};
pub use registry::registry;

/// Opens once and stays open.
pub type Gate = Abort;

pub fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A session with everything it said.
pub struct Chat {
    pub session: Arc<dyn SessionHandle>,
    pub jobs: Arc<Jobs>,
    events: Arc<Mutex<Vec<Event>>>,
    _listening: Subscription,
    _dir: TempDir,
}

impl Chat {
    pub fn new(model: &Arc<Model>) -> Self {
        Self::with(model, Vec::new(), |_, _| {})
    }

    /// A chat with tools and with changed options or parts.
    pub fn with(
        model: &Arc<Model>,
        tools: Vec<Arc<dyn Tool>>,
        change: impl FnOnce(&mut SessionOptions, &mut SessionParts),
    ) -> Self {
        let dir = temp_dir();
        let jobs = Arc::new(Jobs::default());
        let mut parts = parts(&jobs);
        let mut options = session_options(&dir, model.clone(), registry(tools));
        options.response_format = Some(fl_ports::ResponseFormat::Conversation);
        change(&mut options, &mut parts);
        let session = create_session(options, &[], parts).expect("a session");
        let events = Arc::<Mutex<Vec<Event>>>::default();
        let heard = events.clone();
        let listening = session.subscribe(Arc::new(move |event: &Event| {
            lock(&heard).push(event.clone());
        }));
        Self {
            session,
            jobs,
            events,
            _listening: listening,
            _dir: dir,
        }
    }

    /// Starts a run of this chat at once; the future is its end.
    pub fn start(&self, prompt: &str) -> BoxFuture<'static, Result<CommandReply>> {
        self.session.send(Command::Run(Box::new(RunCommand {
            prompt: prompt.into(),
            session_id: self.session.session_id(),
            ..RunCommand::default()
        })))
    }

    pub async fn run(&self, prompt: &str) -> RunResult {
        ended(self.start(prompt).await)
    }

    /// Any command but a run.
    pub async fn send(&self, command: Command) -> Result<Value> {
        match self.session.send(command).await? {
            CommandReply::Json(value) => Ok(value),
            other => Err(Error::internal(format!("unexpected answer {other:?}"))),
        }
    }

    pub async fn add(&self, id: &str, text: &str, mode: Option<QueueItemMode>) -> Result<Value> {
        let add = QueueAdd {
            id: Some(id.into()),
            text: text.into(),
            mode,
            ..QueueAdd::default()
        };
        self.send(Command::QueueAdd(Box::new(add))).await
    }

    pub async fn stop(&self, mode: StopMode) -> Value {
        let stop = Command::Stop {
            mode: Some(mode),
            worker_only: false,
        };
        self.send(stop).await.expect("a stop")
    }

    pub fn events(&self) -> Vec<Event> {
        lock(&self.events).clone()
    }

    /// The events that matter for an order: without states, usage and pieces of text.
    pub fn trail(&self) -> Vec<String> {
        const NOISE: [&str; 4] = ["session.state", "usage", "message.delta", "budget"];
        let names = self
            .events()
            .into_iter()
            .map(|event| event.kind.name().to_owned());
        names
            .filter(|name| !NOISE.contains(&name.as_str()))
            .collect()
    }

    pub fn count(&self, name: &str) -> usize {
        let events = self.events();
        events
            .iter()
            .filter(|event| event.kind.name() == name)
            .count()
    }

    /// Texts of the queue, as the interface sees them.
    pub fn queued(&self) -> Vec<String> {
        let state = self.session.peek().state.expect("a state");
        state.queue.into_iter().map(|item| item.text).collect()
    }

    /// Waits for the event with this number, from one on.
    pub async fn heard(&self, name: &str, number: usize) {
        until(|| self.count(name) >= number).await;
    }

    pub fn prompts(&self) -> Vec<String> {
        let started = |event: Event| match event.kind {
            EventKind::SessionStarted(started) => Some(started.prompt),
            _ => None,
        };
        self.events().into_iter().filter_map(started).collect()
    }
}

pub fn ended(reply: Result<CommandReply>) -> RunResult {
    let reply = reply.expect("the run began");
    reply.into_run().expect("the end of a run")
}

/// Waits until something is true, a few seconds at most.
pub async fn until(ready: impl Fn() -> bool) {
    for _ in 0..2000 {
        if ready() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    panic!("it never happened");
}
