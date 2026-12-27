//! The process that works in the workspace: it answers commands and tells what changed.

use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use fl_base::json::JsonObject;
use fl_base::{BoxFuture, Error, Result, task};
use fl_events::{Command, RoutedCommand};
use fl_move::LIST_CHANGES;
use fl_observability::TelemetryRuntime;
use fl_ports::{CommandInput, CommandServer, CommandTable, Reply, SessionLogs as _, Subscription};
use futures_util::FutureExt as _;
use serde_json::{Map, Value, json};

use super::facts::Facts;
use super::input::{Incoming, parse};
use super::output::{Output, Sink};
use super::storage_gate::{STORAGE_COMMANDS, StorageGate};
use crate::commands::{Runtime, json_of};

/// After these commands the window needs a new status.
const REFRESH_AFTER: [&str; 8] = [
    "hello",
    "status",
    "trust.accept",
    "trust.reject",
    "settings.save",
    "model.set",
    "access.set",
    "provider.actualize",
];
/// Of these the status goes only to who asked.
const LOCAL_REFRESH_ONLY: [&str; 2] = ["hello", "status"];
/// How long a question about a restart waits for commands on their way.
const RESTART_WAIT: Duration = Duration::from_millis(1_250);
const RESTART_POLL: Duration = Duration::from_millis(25);

pub(super) struct Sidecar {
    pub runtime: Arc<Runtime>,
    pub table: CommandTable,
    pub output: Arc<Output>,
    pub gate: Arc<StorageGate>,
    pub facts: Arc<Facts>,
    pub subscriptions: Mutex<Vec<Subscription>>,
    /// Interrupted chats are still being looked for.
    pub recovering: AtomicBool,
    pub in_flight: AtomicUsize,
}

/// Starts `work` at once, so that commands begin in the order they came, and lets it go on beside.
pub(super) fn start(name: &'static str, mut work: BoxFuture<'static, ()>) {
    if (&mut work).now_or_never().is_none() {
        task::spawn(name, work);
    }
}

/// Counts a command for as long as it runs.
struct InFlight<'a>(&'a AtomicUsize);

impl<'a> InFlight<'a> {
    fn new(count: &'a AtomicUsize) -> Self {
        count.fetch_add(1, Ordering::SeqCst);
        Self(count)
    }
}

impl Drop for InFlight<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Sidecar {
    pub fn telemetry(&self) -> &Arc<TelemetryRuntime> {
        &self.runtime.telemetry
    }

    /// Takes the next thing to do.
    pub fn take(self: &Arc<Self>, incoming: Incoming) {
        let sidecar = self.clone();
        match incoming {
            Incoming::Attached(client) => start(
                "greeting",
                Box::pin(async move {
                    match sidecar.status().await {
                        Ok(status) => client.send(&status),
                        Err(error) => Sink::Attached(client).fail(None, &error),
                    }
                }),
            ),
            Incoming::Line(line, sink) => {
                let is_known =
                    |name: &str| self.table.contains(name) || STORAGE_COMMANDS.contains(&name);
                if let Some(input) = parse(&line, &sink, is_known) {
                    start(
                        "command",
                        Box::pin(async move { sidecar.answer(input, sink).await }),
                    );
                }
            }
        }
    }

    /// The state of the chat in front and of the project.
    pub async fn status(&self) -> Result<Value> {
        let app = &self.runtime.app;
        let info = self.facts.refresh(app)?;
        let home = app.lines.as_ref();
        let session_id = match home {
            Some(home) => Some(home.runtime.first()?.session_id.clone()),
            None => None,
        };
        let command = RoutedCommand {
            session_id,
            command: Command::Status,
        };
        let mut status = json_of(app.pool.send(command).await?);
        let rest = json!({
            "telemetry": self.telemetry().status(),
            "sessions": app.pool.activity(),
        });
        if let Value::Object(fields) = &mut status {
            fields.shift_remove("sessionId");
            fields.insert("type".into(), "status".into());
            for more in [serde_json::to_value(info)?, rest] {
                if let Value::Object(more) = more {
                    fields.extend(more);
                }
            }
        }
        Ok(status)
    }

    /// Sends a new status to everyone.
    pub async fn ready(&self) {
        match self.status().await {
            Ok(status) => self.output.broadcast(&status),
            Err(error) => Sink::Local(self.output.clone()).fail(None, &error),
        }
    }

    /// Runs a command of the table. One that panics fails like any other.
    async fn run(&self, input: CommandInput) -> Result<Reply> {
        let kind = input.kind().to_owned();
        let work = AssertUnwindSafe(self.table.call(input)).catch_unwind();
        work.await.unwrap_or_else(|_| {
            Err(Error::internal(format!(
                "The command {kind} stopped unexpectedly."
            )))
        })
    }

    async fn answer(self: Arc<Self>, input: CommandInput, sink: Sink) {
        let request_id = input.request_id().map(str::to_owned);
        let request_id = request_id.as_deref();
        let kind = input.kind().to_owned();
        let kind = kind.as_str();
        let is_restart = kind == "status" && input.get("forRestart") == Some(&Value::Bool(true));
        if is_restart || STORAGE_COMMANDS.contains(&kind) {
            let reply = if is_restart {
                self.before_restart(&input).await
            } else {
                self.gate.command(kind).await
            };
            return match reply {
                Ok(reply) => sink.respond(request_id, reply),
                Err(error) => sink.fail(request_id, &error),
            };
        }
        let _running = InFlight::new(&self.in_flight);
        let started = Instant::now();
        let recorded = (kind != "telemetry.track").then(|| input.to_value());
        let is_refresh = REFRESH_AFTER.contains(&kind);
        let mut outcome = self.run(input).await;
        if is_refresh
            && outcome.is_ok()
            && let Err(error) = self.facts.refresh(&self.runtime.app)
        {
            outcome = Err(error);
        }
        if let Some(command) = recorded {
            let duration = started.elapsed().as_secs_f64() * 1_000.0;
            let reply = outcome.as_ref().ok().and_then(|reply| reply.clone());
            let reply = reply.map(Value::Object);
            let error = outcome.as_ref().err();
            let is_ok = error.is_none();
            self.telemetry()
                .record_command(&command, is_ok, duration, reply.as_ref(), error);
        }
        let reply = match outcome {
            Ok(reply) => reply,
            Err(error) => return sink.fail(request_id, &error),
        };
        if LIST_CHANGES.contains(&kind) {
            self.output
                .broadcast(&json!({ "type": "projects.changed" }));
        }
        // A request always gets exactly one response, also when its result comes as events.
        if reply.is_some() || request_id.is_some() {
            sink.respond(request_id, reply.unwrap_or_default());
        }
        if LOCAL_REFRESH_ONLY.contains(&kind) {
            match self.status().await {
                Ok(status) => sink.send(&status),
                Err(error) => sink.fail(None, &error),
            }
        } else if is_refresh {
            self.ready().await;
        }
    }

    /// Whether nothing would be lost if this process ended now, and whether it still has to do
    /// something later.
    async fn before_restart(&self, input: &CommandInput) -> Result<Map<String, Value>> {
        let is_starting =
            || self.recovering.load(Ordering::SeqCst) || self.in_flight.load(Ordering::SeqCst) > 0;
        // Reads that nobody waits for can still be under way.
        let deadline = Instant::now() + RESTART_WAIT;
        while is_starting() && Instant::now() < deadline {
            tokio::time::sleep(RESTART_POLL).await;
        }
        let app = &self.runtime.app;
        // The workspace in front reads this one from the disk. The events can reach the window
        // before the journal and the index have them.
        if input.get("syncSessions") == Some(&Value::Bool(true)) {
            app.pool.flush(None).await?;
            app.logs().indexed().await?;
        }
        let (mut chats, mut jobs) = (0, 0);
        for entry in app.pool.activity() {
            let peek = &entry.peek;
            let questions = peek
                .state
                .as_ref()
                .and_then(|state| state.questions.as_ref());
            let is_working = peek.running
                || peek.approvals > 0
                || peek.jobs > 0
                || questions.is_some_and(|questions| !questions.is_empty());
            chats += usize::from(is_working);
            jobs += peek.jobs;
        }
        let terminals = app.terminal().tabs();
        let terminals = terminals.iter().filter(|tab| tab.running).count();
        let is_restartable = !is_starting()
            && !app.review.busy()
            && !app.pool.is_busy()
            && chats == 0
            && terminals == 0;
        let mut reply = Map::from_iter([("restartable".to_owned(), is_restartable.into())]);
        // What a person is told before an update cuts it off.
        let work = json!({ "chats": chats, "tasks": jobs, "terminals": terminals });
        reply.insert("work".into(), work);
        if let Some(schedules) = &self.runtime.schedules {
            reply.insert("scheduled".into(), schedules.holds().await?.into());
        }
        Ok(reply)
    }

    /// Stops listening to the app.
    pub fn unfollow(&self) {
        let mut subscriptions = self
            .subscriptions
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        subscriptions.clear();
    }
}

/// The commands as an agent runs them.
pub(super) struct AgentCommands(pub std::sync::Weak<Sidecar>);

impl CommandServer for AgentCommands {
    fn command(&self, name: &str, args: JsonObject) -> BoxFuture<'static, Result<Reply>> {
        let (sidecar, input) = (self.0.upgrade(), CommandInput::new(name, args));
        Box::pin(async move {
            let sidecar = sidecar.ok_or_else(|| Error::internal("The app is closing."))?;
            let is_refresh = REFRESH_AFTER.contains(&input.kind());
            let reply = sidecar.table.call(input).await?;
            // The interface learns about a change an agent made as it does about its own.
            if is_refresh {
                sidecar.ready().await;
            }
            Ok(reply)
        })
    }

    fn broadcast(&self, message: Value) {
        if let Some(sidecar) = self.0.upgrade() {
            sidecar.output.broadcast(&message);
        }
    }
}
