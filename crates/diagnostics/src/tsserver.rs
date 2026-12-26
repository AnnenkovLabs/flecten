//! A `tsserver` kept warm for the JavaScript and TypeScript files of a project.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use fl_base::env::which;
use fl_base::{Abort, BoxFuture};
use fl_ports::DiagnosticItem;
use serde_json::{Map, Value, json};

use crate::peer::{NoReply, Peer, Want};
use crate::tsserver_map;

const COLD_TIMEOUT: Duration = Duration::from_secs(4);
const WARM_TIMEOUT: Duration = Duration::from_millis(1500);
const MAX_FAILURES: u32 = 2;

/// The command of the project's own server, else of an installed one; only with a config file.
fn command(cwd: &Path) -> Option<Vec<OsString>> {
    if !cwd.join("tsconfig.json").exists() && !cwd.join("jsconfig.json").exists() {
        return None;
    }
    let local = cwd.join("node_modules/typescript/lib/tsserver.js");
    let mut command = match which("node").or_else(|| which("bun")) {
        Some(runtime) if local.exists() => vec![runtime.into_os_string(), local.into_os_string()],
        _ => vec![which("tsserver")?.into_os_string()],
    };
    command.push("--disableAutomaticTypingAcquisition".into());
    Some(command)
}

#[derive(Default)]
struct State {
    peer: Option<Peer>,
    seq: i64,
    opened: HashSet<String>,
    warm: bool,
}

pub(crate) struct TsServerClient {
    cwd: PathBuf,
    state: tokio::sync::Mutex<State>,
    failures: AtomicU32,
    disposed: AtomicBool,
}

enum Stop {
    Aborted,
    Broken,
}

impl TsServerClient {
    pub(crate) fn new(cwd: &Path) -> Arc<Self> {
        Arc::new(Self {
            cwd: cwd.to_owned(),
            state: tokio::sync::Mutex::default(),
            failures: AtomicU32::new(0),
            disposed: AtomicBool::new(false),
        })
    }

    pub(crate) fn is_available(&self) -> bool {
        !self.disposed.load(Ordering::SeqCst)
            && self.failures.load(Ordering::SeqCst) < MAX_FAILURES
            && command(&self.cwd).is_some()
    }

    fn ensure_started(&self, state: &mut State) -> bool {
        if state.peer.as_mut().is_some_and(Peer::is_alive) {
            return true;
        }
        let Some(command) = command(&self.cwd) else {
            return false;
        };
        let Ok(peer) = Peer::spawn(&command, &self.cwd) else {
            self.failures.store(MAX_FAILURES, Ordering::SeqCst);
            return false;
        };
        state.peer = Some(peer);
        state.opened.clear();
        state.warm = false;
        true
    }

    async fn send(&self, state: &mut State, name: &str, arguments: Value) -> Result<(), Stop> {
        state.seq += 1;
        let message =
            json!({"seq": state.seq, "type": "request", "command": name, "arguments": arguments});
        match &state.peer {
            Some(peer) if peer.send_line(&message).await => Ok(()),
            _ => Err(Stop::Broken),
        }
    }

    async fn request(
        &self,
        state: &mut State,
        name: &str,
        arguments: Value,
        signal: &Abort,
    ) -> Result<Value, Stop> {
        let limit = if state.warm {
            WARM_TIMEOUT
        } else {
            COLD_TIMEOUT
        };
        let Some(peer) = &state.peer else {
            return Err(Stop::Broken);
        };
        let reply = peer.expect(Want::TsResponse(state.seq + 1));
        self.send(state, name, arguments).await?;
        reply.wait(limit, signal).await.map_err(|why| match why {
            NoReply::Aborted => Stop::Aborted,
            NoReply::Timeout | NoReply::Failed => Stop::Broken,
        })
    }

    /// Opens the file anew with this content.
    async fn open(&self, state: &mut State, file: &str, content: &str) -> Result<(), Stop> {
        if state.opened.remove(file) {
            self.send(state, "close", json!({"file": file})).await?;
        }
        let arguments = json!({"file": file, "fileContent": content});
        self.send(state, "open", arguments).await?;
        state.opened.insert(file.to_owned());
        Ok(())
    }

    fn finish<T>(&self, state: &mut State, result: Result<T, Stop>) -> Option<T> {
        match result {
            Ok(value) => {
                state.warm = true;
                self.failures.store(0, Ordering::SeqCst);
                Some(value)
            }
            Err(Stop::Aborted) => None,
            Err(Stop::Broken) => {
                self.failures.fetch_add(1, Ordering::SeqCst);
                state.peer = None;
                None
            }
        }
    }

    /// The errors of the file with this content; `None` when the server cannot tell.
    pub(crate) fn check(
        self: Arc<Self>,
        file: PathBuf,
        content: String,
        signal: Abort,
    ) -> BoxFuture<'static, Option<Vec<DiagnosticItem>>> {
        let work = async move {
            let mut state = self.state.lock().await;
            if signal.is_aborted() || !self.is_available() || !self.ensure_started(&mut state) {
                return Ok(None);
            }
            let file = file.to_string_lossy().into_owned();
            let result = async {
                self.open(&mut state, &file, &content).await?;
                let mut found = Vec::new();
                for name in ["syntacticDiagnosticsSync", "semanticDiagnosticsSync"] {
                    let arguments = json!({"file": file});
                    let body = self.request(&mut state, name, arguments, &signal).await?;
                    found.extend(tsserver_map::errors(&file, &body));
                }
                Ok(found)
            }
            .await;
            Ok(self.finish(&mut state, result))
        };
        let done = fl_base::task::detached("tsserver-check", Box::pin(work));
        Box::pin(async move { done.await.ok().flatten() })
    }

    /// Answers a language server method from `tsserver`; `None` when it cannot.
    pub(crate) fn query(
        self: Arc<Self>,
        file: PathBuf,
        content: String,
        method: String,
        params: Map<String, Value>,
        signal: Abort,
    ) -> BoxFuture<'static, Option<Value>> {
        let work = async move {
            let file = file.to_string_lossy().into_owned();
            let Some((name, arguments)) = tsserver_map::request(&method, &file, &params) else {
                return Ok(None);
            };
            let mut state = self.state.lock().await;
            if signal.is_aborted() || !self.is_available() || !self.ensure_started(&mut state) {
                return Ok(None);
            }
            let result = async {
                self.open(&mut state, &file, &content).await?;
                self.request(&mut state, name, arguments, &signal).await
            }
            .await;
            let body = self.finish(&mut state, result);
            Ok(body.map(|body| tsserver_map::response(name, &body)))
        };
        let done = fl_base::task::detached("tsserver-query", Box::pin(work));
        Box::pin(async move { done.await.ok().flatten() })
    }

    pub(crate) async fn dispose(&self) {
        self.disposed.store(true, Ordering::SeqCst);
        let mut state = self.state.lock().await;
        let _ = self.send(&mut state, "exit", Value::Null).await;
        if let Some(peer) = state.peer.take() {
            peer.end().await;
        }
    }
}
