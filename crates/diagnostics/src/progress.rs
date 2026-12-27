//! What a language server says on its own: the work it has under way, and the diagnostics of the
//! file that is being checked.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

use fl_base::Abort;
use serde_json::Value;
use tokio::sync::watch;
use tokio::time::{Instant, timeout_at};

/// How long a server must have been silent to count as done.
const SETTLE: Duration = Duration::from_millis(800);
/// The longest wait for a server that keeps working.
const BUSY_LIMIT: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(crate) struct State {
    /// Tokens of the work the server has announced and not ended.
    busy: HashSet<String>,
    watched: Option<PathBuf>,
    latest: Option<Value>,
}

#[derive(Default)]
pub(crate) struct Progress(watch::Sender<State>);

impl Progress {
    /// Takes a notification of the server.
    pub(crate) fn take(&self, message: &Value, names: impl Fn(&str, &std::path::Path) -> bool) {
        let params = &message["params"];
        match message["method"].as_str() {
            Some("$/progress") => {
                let token = params["token"].to_string();
                match params["value"]["kind"].as_str() {
                    Some("begin") => self.0.send_modify(|state| {
                        state.busy.insert(token);
                    }),
                    Some("end") => self.0.send_modify(|state| {
                        state.busy.remove(&token);
                    }),
                    _ => {}
                }
            }
            Some("textDocument/publishDiagnostics") if params["diagnostics"].is_array() => {
                self.0.send_if_modified(|state| {
                    let found = params["uri"].as_str().zip(state.watched.as_deref());
                    let wanted = found.is_some_and(|(uri, file)| names(uri, file));
                    if wanted {
                        state.latest = Some(params["diagnostics"].clone());
                    }
                    wanted
                });
            }
            _ => {}
        }
    }

    /// The server is gone: nothing is under way any more.
    pub(crate) fn end(&self) {
        self.0.send_modify(|state| state.busy.clear());
    }

    pub(crate) fn busy(&self) -> bool {
        !self.0.borrow().busy.is_empty()
    }

    /// Collects the diagnostics of `file` from now on; call it before the message that brings them.
    pub(crate) fn watch(&self, file: PathBuf) {
        self.0.send_modify(|state| {
            state.watched = Some(file);
            state.latest = None;
        });
    }

    /// Waits until the server has done its work and then stayed silent. Without diagnostics yet,
    /// an idle server has `first` to publish some. Returns the last ones of the watched file;
    /// `None` when there were none or the signal stopped the wait.
    pub(crate) async fn settled(&self, first: Option<Duration>, signal: &Abort) -> Option<Value> {
        let mut changes = self.0.subscribe();
        let started = Instant::now();
        let wait = async {
            loop {
                let (busy, found) = {
                    let state = changes.borrow_and_update();
                    (!state.busy.is_empty(), state.latest.is_some())
                };
                let until = match first {
                    _ if busy => started + BUSY_LIMIT,
                    Some(first) if !found => started + first,
                    _ => Instant::now() + SETTLE,
                };
                if !matches!(timeout_at(until, changes.changed()).await, Ok(Ok(()))) {
                    break;
                }
            }
        };
        tokio::select! {
            _ = tokio::time::timeout(BUSY_LIMIT, wait) => self.0.borrow().latest.clone(),
            _ = signal.cancelled() => None,
        }
    }
}
