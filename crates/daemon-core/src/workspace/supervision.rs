use std::sync::{Arc, MutexGuard, Weak};

use fl_base::Error;
use fl_base::json::{self, JsonObject};
use serde_json::Value;

use super::Workspace;
use super::state::{Owner, Queued, Slot, State};
use crate::runtime_process::{RuntimeHandlers, RuntimeProcess};
use crate::schema::Retention;
use crate::wire;

/// Listens to one start of the runtime. What an older start still says is not for the current one.
struct Listener {
    workspace: Weak<Workspace>,
    start: u64,
}

impl RuntimeHandlers for Listener {
    fn line(&self, line: &str) {
        if let Some(workspace) = self.workspace.upgrade() {
            workspace.on_line(self.start, line);
        }
    }

    fn oversize(&self) {
        self.line("");
    }

    fn stderr(&self, line: &str) {
        if let Some(workspace) = self.workspace.upgrade() {
            workspace.log(line);
        }
    }

    fn exit(&self, code: Option<i32>, signal: Option<&str>) {
        if let Some(workspace) = self.workspace.upgrade() {
            workspace.on_exit(self.start, code, signal);
        }
    }
}

impl Workspace {
    /// Sends a line to the runtime, which starts for it when it does not run.
    pub(super) fn forward(
        &self,
        mut state: MutexGuard<'_, State>,
        line: String,
        request_id: Option<String>,
    ) {
        state.outbox.push_back(Queued { line, request_id });
        self.start(state);
    }

    /// Makes sure that a runtime is there and gets what waits for it.
    pub(super) fn start(&self, mut state: MutexGuard<'_, State>) {
        if state.runtime.is_some() || state.stopping.is_some() {
            drop(state);
            return self.pump();
        }
        state.ready = false;
        state.restarts.cancel();
        state.boot_cursor = state.ring.head();
        state.starts += 1;
        let start = state.starts;
        state.runtime = Some(Slot {
            id: start,
            process: None,
        });
        drop(state);
        let listener = Arc::new(Listener {
            workspace: self.this.clone(),
            start,
        });
        let _guard = self.runtime.enter();
        match (self.options.spawn)(&self.options.cwd, self.options.projectless, listener) {
            Ok(process) => self.started(start, process),
            Err(error) => self.not_started(start, &error),
        }
    }

    fn started(&self, start: u64, process: Arc<dyn RuntimeProcess>) {
        let mut state = self.lock();
        let Some(slot) = state.runtime.as_mut().filter(|slot| slot.id == start) else {
            return; // It has ended already.
        };
        slot.process = Some(Arc::clone(&process));
        // Somebody asked it to stop while it was starting.
        let finish = state
            .stopping
            .as_mut()
            .and_then(|stopping| stopping.finish.take());
        drop(state);
        match finish {
            Some(finish) => self.end(process, finish),
            None => self.pump(),
        }
    }

    fn not_started(&self, start: u64, error: &Error) {
        self.log(&format!("runtime did not start: {}", error.message));
        let mut state = self.lock();
        if state.runtime.as_ref().is_none_or(|slot| slot.id != start) {
            return;
        }
        state.runtime = None;
        state.restart = false;
        if let Some(stopping) = state.stopping.take()
            && let Some(finish) = stopping.finish
        {
            finish.send_replace(true);
        }
        self.fell(state, wire::agent_exit(None, None, Some(&error.message)));
    }

    /// Hands the outbox to the runtime, one caller at a time and without the lock.
    fn pump(&self) {
        let mut state = self.lock();
        if state.sending {
            return;
        }
        while state.stopping.is_none()
            && let Some(process) = state.runtime.as_ref().and_then(|slot| slot.process.clone())
            && let Some(next) = state.outbox.pop_front()
        {
            state.sending = true;
            drop(state);
            process.send(&next.line);
            state = self.lock();
        }
        state.sending = false;
    }

    fn on_line(&self, start: u64, line: &str) {
        let is_current =
            |state: &State| state.runtime.as_ref().is_some_and(|slot| slot.id == start);
        if !is_current(&self.lock()) {
            return;
        }
        let Ok(Value::Object(message)) = json::parse(line) else {
            return self.announce(wire::protocol_error());
        };
        self.observe(&message);
        let text = |key: &str| message.get(key).and_then(Value::as_str);
        let kind = text("type");
        if self.options.lines && kind == Some("lines.push") {
            return;
        }
        if (kind, text("code")) == (Some("error"), Some("startup_failed")) {
            let reason = text("message").unwrap_or_default();
            self.log(&format!("runtime did not start: {reason}"));
        }
        let event = message.get("event").and_then(|event| event.get("kind"));
        // A picture of the browser is only good now: no client catches up on it.
        if kind == Some("browser.event") && event.is_some_and(|kind| kind == "frame") {
            return self.live(line, true);
        }
        let mut state = self.lock();
        if kind == Some("response")
            && let Some(request_id) = text("requestId")
        {
            match state.pending.shift_remove(request_id) {
                Some(Owner::Client(client_id)) => state.append(line, Some(&client_id)),
                Some(Owner::Waiter(waiter)) => {
                    let _ = waiter.send(Ok(line.to_owned()));
                }
                None => {}
            }
            return;
        }
        match (kind, text("code")) {
            (Some("error"), Some("project_locked")) if text("message").is_some() => {
                state.locked = text("message").map(str::to_owned);
            }
            (Some("status"), _) if is_current(&state) => {
                state.locked = None;
                state.ready = true;
                state.restarts.recovered();
            }
            _ => {}
        }
        state.append(line, None);
    }

    fn on_exit(&self, start: u64, code: Option<i32>, signal: Option<&str>) {
        let is_current =
            |state: &State| state.runtime.as_ref().is_some_and(|slot| slot.id == start);
        if !is_current(&self.lock()) {
            return;
        }
        let exit = wire::agent_exit(code, signal, None);
        // Before the place is free, so nothing of the next runtime is seen earlier.
        if self.options.location.is_none() {
            self.observe(&exit);
        }
        let mut state = self.lock();
        if !is_current(&state) {
            return;
        }
        state.runtime = None;
        state.ready = false;
        if state.stopping.is_some() {
            // What came in while the runtime was stopping goes to the next one, which answers it.
            state.fail_pending(true);
        } else {
            self.fell(state, exit);
        }
    }

    /// The runtime is gone although nobody asked for it. An `always` workspace may have nobody attached
    /// to notice and send the command that starts it again, so the daemon brings it back itself.
    fn fell(&self, mut state: MutexGuard<'_, State>, exit: JsonObject) {
        state.outbox.clear();
        state.fail_pending(false);
        state.append(&wire::line(exit), None);
        if self.options.retain != Retention::Always || state.closed || state.locked.is_some() {
            return;
        }
        let this = self.this.clone();
        let planned = state.restarts.schedule(Box::new(move || {
            let Some(this) = this.upgrade() else { return };
            let state = this.lock();
            if state.runtime.is_none()
                && state.stopping.is_none()
                && !state.closed
                && state.locked.is_none()
            {
                this.start(state);
            }
        }));
        drop(state);
        if !planned {
            self.observe(&wire::runtime_exhausted());
            self.log("runtime keeps exiting; waiting for a command");
        }
    }
}
