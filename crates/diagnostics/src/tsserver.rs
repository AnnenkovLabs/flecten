//! A `tsserver` kept warm for the JavaScript and TypeScript files of a project.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use fl_base::env::which;
use fl_base::{Abort, BoxFuture};
use fl_ports::DiagnosticItem;
use serde_json::{Map, Value, json};

use crate::health::Health;
use crate::inner::read;
use crate::lsp_spec::TS_MANIFESTS;
use crate::peer::{NoReply, Peer, Want};
use crate::tsserver_map;

const COLD_TIMEOUT: Duration = Duration::from_secs(4);
const WARM_TIMEOUT: Duration = Duration::from_millis(1500);

/// The command of the project's own server, else of an installed one; only with a config file.
/// The packages of a project may be installed in a folder above it, up to the opened `workspace`.
fn command(root: &Path, workspace: &Path) -> Option<Vec<OsString>> {
    if !TS_MANIFESTS.iter().any(|name| root.join(name).exists()) {
        return None;
    }
    let local = root
        .ancestors()
        .take_while(|folder| folder.starts_with(workspace))
        .map(|folder| folder.join("node_modules/typescript/lib/tsserver.js"))
        .find(|path| path.exists());
    let mut command = match (which("node").or_else(|| which("bun")), local) {
        (Some(runtime), Some(local)) => vec![runtime.into_os_string(), local.into_os_string()],
        _ => vec![which("tsserver")?.into_os_string()],
    };
    command.push("--disableAutomaticTypingAcquisition".into());
    Some(command)
}

#[derive(Default)]
struct State {
    peer: Option<Peer>,
    seq: i64,
    /// The files the server holds, with the hash of the text: it does not read them from disk.
    opened: HashMap<String, [u8; 32]>,
    warm: bool,
}

pub(crate) struct TsServerClient {
    cwd: PathBuf,
    /// The opened folder, which `cwd` is in.
    workspace: PathBuf,
    state: tokio::sync::Mutex<State>,
    /// Apart from `state`, which is held for as long as a request runs.
    health: Mutex<Health>,
    disposed: AtomicBool,
}

enum Stop {
    Aborted,
    Broken,
    Slow,
    Refused,
}

impl TsServerClient {
    pub(crate) fn new(cwd: &Path, workspace: &Path) -> Arc<Self> {
        Arc::new(Self {
            cwd: cwd.to_owned(),
            workspace: workspace.to_owned(),
            state: tokio::sync::Mutex::default(),
            health: Mutex::default(),
            disposed: AtomicBool::new(false),
        })
    }

    fn health(&self) -> std::sync::MutexGuard<'_, Health> {
        self.health.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn is_available(&self) -> bool {
        !self.disposed.load(Ordering::SeqCst)
            && self.health().usable()
            && command(&self.cwd, &self.workspace).is_some()
    }

    fn ensure_started(&self, state: &mut State) -> bool {
        if state.peer.as_mut().is_some_and(Peer::is_alive) {
            return true;
        }
        let Some(command) = command(&self.cwd, &self.workspace) else {
            return false;
        };
        let Ok(peer) = Peer::spawn(&command, &self.cwd, None) else {
            self.health().fail();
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
            NoReply::Timeout => Stop::Slow,
            NoReply::Refused => Stop::Refused,
            NoReply::Failed => Stop::Broken,
        })
    }

    /// Opens the file anew with this content.
    async fn open(&self, state: &mut State, file: &str, content: &str) -> Result<(), Stop> {
        if state.opened.remove(file).is_some() {
            self.send(state, "close", json!({"file": file})).await?;
        }
        let arguments = json!({"file": file, "fileContent": content});
        self.send(state, "open", arguments).await?;
        let hash = fl_base::hash::sha256(content.as_bytes());
        state.opened.insert(file.to_owned(), hash);
        Ok(())
    }

    /// Brings the other open files up to the disk: a command or git may have changed them.
    async fn refresh(&self, state: &mut State, asked: &str) -> Result<(), Stop> {
        let known: Vec<_> = state.opened.clone().into_iter().collect();
        for (file, hash) in known.iter().filter(|(file, _)| file != asked) {
            match read(Path::new(file)).await {
                Some(text) if fl_base::hash::sha256(text.as_bytes()) != *hash => {
                    self.open(state, file, &text).await?;
                }
                Some(_) => {}
                None => {
                    state.opened.remove(file);
                    self.send(state, "close", json!({"file": file})).await?;
                }
            }
        }
        Ok(())
    }

    fn finish<T>(&self, state: &mut State, result: Result<T, Stop>) -> Option<T> {
        match result {
            Ok(value) => {
                state.warm = true;
                self.health().succeed();
                Some(value)
            }
            Err(Stop::Aborted | Stop::Refused) => None,
            Err(Stop::Slow) => {
                // A busy server keeps what it has read; only a silent one goes.
                if self.health().fail() {
                    state.peer = None;
                }
                None
            }
            Err(Stop::Broken) => {
                self.health().fail();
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
                self.refresh(&mut state, &file).await?;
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
                self.refresh(&mut state, &file).await?;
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
