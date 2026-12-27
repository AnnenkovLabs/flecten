use std::sync::Arc;
use std::time::Duration;

use fl_base::json::{self, JsonObject, stringify};
use fl_base::{BoxFuture, Error, Result, hash, task};
use fl_ports::CommandInput;
use serde_json::{Value, json};
use tokio::sync::oneshot;
use tokio::time::{Instant, sleep, timeout};

use super::state::{Owner, State};
use super::{Stream, Workspace};
use crate::problem::{ProblemCode, refuse};
use crate::wire;

/// How long a burst of reads may take to finish before a restart gives up.
const SETTLE: Duration = Duration::from_millis(1_750);
const SETTLE_STEP: Duration = Duration::from_millis(25);
const PROBE_TIMEOUT: Duration = Duration::from_secs(2);
const CLOSED: &str = "workspace is closed";
/// How far back a repeated command is still known.
const REMEMBERED: usize = 5_000;

impl Workspace {
    /// A command of an attached client; its reply comes back on that client's streams.
    pub fn command(
        self: &Arc<Self>,
        command: CommandInput,
        client_id: &str,
        stream: Option<&Arc<Stream>>,
    ) {
        let request_id = command.request_id().map(str::to_owned);
        if let Some(daemon) = &self.options.daemon {
            let id = request_id.as_deref().unwrap_or_default();
            if let Some(answer) = daemon(&command, id, stream, self) {
                let (this, client_id) = (Arc::clone(self), client_id.to_owned());
                let _guard = self.runtime.enter();
                task::spawn(
                    "daemon command",
                    Box::pin(async move {
                        let answer = answer.await;
                        if request_id.is_some() {
                            this.reply(&client_id, answer);
                        }
                    }),
                );
                return;
            }
        }
        let mut state = self.lock();
        if let Some(refusal) = refusal(&mut state, &command, request_id.as_deref()) {
            let answer = match &request_id {
                Some(id) => wire::failed_response(id, &refusal),
                None if state.draining => wire::invalid_input(&refusal),
                None => return,
            };
            state.append(&wire::line(answer), Some(client_id));
            return;
        }
        if let Some(id) = &request_id {
            state
                .pending
                .insert(id.clone(), Owner::Client(client_id.to_owned()));
        }
        self.forward(state, stringify(&command.into_value()), request_id);
    }

    /// Notes a command of a socket and says whether it is the first of its id. A client that lost
    /// its socket repeats what got no reply, and that must not run twice: not while the runtime or
    /// the daemon works on it, and not once the reply is on its way.
    pub(crate) fn arrives(&self, request_id: &str) -> bool {
        let mut state = self.lock();
        if state.arrived.iter().any(|known| known == request_id) {
            return false;
        }
        if state.arrived.len() == REMEMBERED {
            state.arrived.pop_front();
        }
        state.arrived.push_back(request_id.to_owned());
        true
    }

    /// A command over plain HTTP: resolves with the `response` line of the runtime. It begins at the
    /// call and runs to its end, also when nobody waits for the result any more. `client_id` names the
    /// client whose open stream it belongs to.
    pub fn request(
        self: &Arc<Self>,
        command: CommandInput,
        limit: Duration,
        client_id: Option<&str>,
    ) -> BoxFuture<'static, Result<String>> {
        let request_id = command
            .request_id()
            .map_or_else(|| format!("http-{}", hash::uuid()), str::to_owned);
        if let Some(daemon) = &self.options.daemon {
            let stream = client_id.and_then(|id| {
                let state = self.lock();
                state
                    .streams
                    .iter()
                    .find(|stream| stream.is_local() && stream.client_id() == id)
                    .cloned()
            });
            if let Some(answer) = daemon(&command, &request_id, stream.as_ref(), self) {
                let _guard = self.runtime.enter();
                return task::detached(
                    "daemon request",
                    Box::pin(async move { Ok(wire::line(answer.await)) }),
                );
            }
        }
        self.ask(command, request_id, limit, true)
    }

    /// Closes the gate for new commands and asks the live runtime, not a stale status, whether it may
    /// stop now. `cancel_restart` opens the gate again.
    pub fn prepare_restart(self: &Arc<Self>) -> BoxFuture<'static, Result<bool>> {
        let this = Arc::clone(self);
        Box::pin(async move {
            if this.is_elsewhere() {
                return Ok(true);
            }
            // Settings performs a burst of reads as it opens. Let them finish before closing the gate.
            let deadline = Instant::now() + SETTLE;
            while !this.lock().pending.is_empty() && Instant::now() < deadline {
                sleep(SETTLE_STEP).await;
            }
            {
                let mut state = this.lock();
                state.draining = true;
                if state.closed
                    || state.stopping.is_some()
                    || state.restarts.is_pending()
                    || !state.pending.is_empty()
                    || !state.outbox.is_empty()
                {
                    return Ok(false);
                }
            }
            this.restartable().await
        })
    }

    /// Whether stopping the runtime now interrupts nothing.
    pub fn restartable(self: &Arc<Self>) -> BoxFuture<'static, Result<bool>> {
        let this = Arc::clone(self);
        Box::pin(async move {
            if this.is_elsewhere() {
                return Ok(true);
            }
            {
                let state = this.lock();
                if state.runtime.is_none() || !state.ready {
                    return Ok(state.runtime.is_none());
                }
            }
            let mut fields = JsonObject::new();
            fields.insert("forRestart".into(), true.into());
            let probe = CommandInput::new("status", fields);
            let line = this
                .ask(
                    probe,
                    format!("restart-{}", hash::uuid()),
                    PROBE_TIMEOUT,
                    false,
                )
                .await?;
            let reply = json::parse(&line)?;
            Ok(reply["ok"] == json!(true) && reply["restartable"] == json!(true))
        })
    }

    /// Accepts commands again after `prepare_restart`.
    pub fn cancel_restart(&self) {
        self.lock().draining = false;
    }

    /// `gated` refuses what `refusal` names; the daemon's own probe passes a closed gate.
    fn ask(
        self: &Arc<Self>,
        command: CommandInput,
        request_id: String,
        limit: Duration,
        gated: bool,
    ) -> BoxFuture<'static, Result<String>> {
        let refused = |reason| -> BoxFuture<'static, Result<String>> {
            let refused = refuse(409, ProblemCode::CommandRefused, reason);
            Box::pin(std::future::ready(Err(refused)))
        };
        let hold = self.retain_task();
        let (answer, answered) = oneshot::channel();
        let from_lines = command.kind() == "run"
            && command.get("origin").and_then(Value::as_str) == Some("lines");
        // Checked and entered under one lock, or a close or the same id could come in between.
        let mut state = self.lock();
        let reason = if gated {
            refusal(&mut state, &command, Some(&request_id))
        } else {
            state.closed.then(|| CLOSED.to_owned())
        };
        if let Some(reason) = reason {
            return refused(reason);
        }
        let Value::Object(mut fields) = command.into_value() else {
            return Box::pin(std::future::ready(Err(Error::internal(
                "a command is an object",
            ))));
        };
        state
            .pending
            .insert(request_id.clone(), Owner::Waiter(answer));
        if from_lines {
            drop(state);
            self.observe(&fields);
            state = self.lock();
            if state.closed {
                state.pending.shift_remove(&request_id);
                return refused(CLOSED.to_owned());
            }
        }
        fields.insert("requestId".into(), request_id.clone().into());
        self.forward(state, wire::line(fields), Some(request_id.clone()));
        let this = Arc::clone(self);
        let _guard = self.runtime.enter();
        task::detached(
            "request",
            Box::pin(async move {
                let answered = timeout(limit, answered).await;
                if answered.is_err() {
                    this.lock().pending.shift_remove(&request_id);
                }
                drop(hold);
                let message = format!("no response within {} ms", limit.as_millis());
                answered
                    .map_err(|_| refuse(504, ProblemCode::CommandTimeout, message))?
                    .map_err(|_| Error::internal("the request was forgotten"))?
            }),
        )
    }
}

/// Why the workspace does not take the command now. A locked project starts again on an explicit
/// retry or a new task, never on a background poll.
fn refusal(state: &mut State, command: &CommandInput, request_id: Option<&str>) -> Option<String> {
    if state.closed {
        return Some(CLOSED.to_owned());
    }
    if state.draining {
        return Some("daemon is restarting".to_owned());
    }
    if state.locked.is_some() {
        if !matches!(command.kind(), "hello" | "run") {
            return state.locked.clone();
        }
        state.locked = None;
    }
    request_id
        .is_some_and(|id| state.pending.contains_key(id))
        .then(|| "requestId is already in flight".to_owned())
}
