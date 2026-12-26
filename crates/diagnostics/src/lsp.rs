//! One language server, kept running; its requests go one after another.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use fl_base::{Abort, BoxFuture};
use fl_ports::{DiagnosticItem, DiagnosticSeverity};
use serde_json::{Map, Value, json};
use tokio::time::Instant;

use crate::lsp_items::published_items;
use crate::lsp_spec::LspServerSpec;
use crate::peer::{NoReply, Peer, Want, file_uri};

const COLD_TIMEOUT: Duration = Duration::from_secs(15);
const WARM_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_FAILURES: u32 = 3;
const COOLDOWN: Duration = Duration::from_secs(60);

#[derive(Default)]
struct State {
    peer: Option<Peer>,
    next_id: i64,
    versions: HashMap<String, i64>,
    failures: u32,
    cooldown_until: Option<Instant>,
}

pub(crate) struct LspClient {
    cwd: PathBuf,
    spec: LspServerSpec,
    state: tokio::sync::Mutex<State>,
    disposed: AtomicBool,
}

/// Why an operation gave nothing: the signal stopped it, or the server is at fault.
enum Stop {
    Aborted,
    Broken,
}

impl State {
    fn record_failure(&mut self) {
        self.failures += 1;
        if self.failures >= MAX_FAILURES {
            self.cooldown_until = Some(Instant::now() + COOLDOWN);
        }
        self.peer = None;
    }

    fn succeed(&mut self) {
        self.failures = 0;
        self.cooldown_until = None;
    }

    fn usable(&mut self) -> bool {
        if self.failures < MAX_FAILURES {
            return true;
        }
        if self
            .cooldown_until
            .is_some_and(|until| Instant::now() < until)
        {
            return false;
        }
        self.succeed();
        true
    }
}

impl LspClient {
    pub(crate) fn new(cwd: &Path, spec: LspServerSpec) -> Arc<Self> {
        Arc::new(Self {
            cwd: cwd.to_owned(),
            spec,
            state: tokio::sync::Mutex::default(),
            disposed: AtomicBool::new(false),
        })
    }

    fn usable(&self, state: &mut State, signal: &Abort) -> bool {
        !self.disposed.load(Ordering::SeqCst) && !signal.is_aborted() && state.usable()
    }

    async fn request(
        &self,
        state: &mut State,
        method: &str,
        params: Value,
        limit: Duration,
        signal: &Abort,
    ) -> Result<Value, Stop> {
        state.next_id += 1;
        let id = state.next_id;
        let Some(peer) = &state.peer else {
            return Err(Stop::Broken);
        };
        let reply = peer.expect(Want::Response(id));
        let message = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        if !peer.send_framed(&message).await {
            return Err(Stop::Broken);
        }
        reply.wait(limit, signal).await.map_err(|why| match why {
            NoReply::Aborted => Stop::Aborted,
            NoReply::Timeout | NoReply::Failed => Stop::Broken,
        })
    }

    async fn notify(&self, state: &State, method: &str, params: Value) -> Result<(), Stop> {
        let message = json!({"jsonrpc": "2.0", "method": method, "params": params});
        match &state.peer {
            Some(peer) if peer.send_framed(&message).await => Ok(()),
            _ => Err(Stop::Broken),
        }
    }

    /// Starts and initializes the server when none runs; returns whether it was already running.
    async fn start(&self, state: &mut State, signal: &Abort) -> Result<bool, Stop> {
        if state.peer.as_mut().is_some_and(Peer::is_alive) {
            return Ok(true);
        }
        state.versions.clear();
        state.peer = Some(Peer::spawn(&self.spec.command, &self.cwd).map_err(|_| Stop::Broken)?);
        let params = json!({
            "processId": std::process::id(),
            "rootUri": file_uri(&self.cwd),
            "capabilities": {"textDocument": {"publishDiagnostics": {}}},
        });
        let ready = async {
            self.request(state, "initialize", params, COLD_TIMEOUT, signal)
                .await?;
            self.notify(state, "initialized", json!({})).await
        }
        .await;
        if ready.is_err() {
            state.peer = None;
        }
        ready.map(|()| false)
    }

    /// Sends the whole text of the document; returns its version.
    async fn sync(
        &self,
        state: &mut State,
        uri: &str,
        (language_id, content): (&str, &str),
    ) -> Result<(), Stop> {
        let version = state.versions.get(uri).copied().unwrap_or(0) + 1;
        if version == 1 {
            let document = json!({
                "uri": uri,
                "languageId": language_id,
                "version": version,
                "text": content,
            });
            let params = json!({"textDocument": document});
            self.notify(state, "textDocument/didOpen", params).await?;
        } else {
            let params = json!({
                "textDocument": {"uri": uri, "version": version},
                "contentChanges": [{"text": content}],
            });
            self.notify(state, "textDocument/didChange", params).await?;
        }
        state.versions.insert(uri.to_owned(), version);
        Ok(())
    }

    async fn published(
        &self,
        state: &mut State,
        file: &Path,
        document: (&str, &str),
        signal: &Abort,
    ) -> Result<Option<Value>, Stop> {
        self.start(state, signal).await?;
        let uri = file_uri(file);
        let limit = if state.versions.contains_key(&uri) {
            WARM_TIMEOUT
        } else {
            COLD_TIMEOUT
        };
        let Some(peer) = &state.peer else {
            return Err(Stop::Broken);
        };
        let reply = peer.expect(Want::Diagnostics(file.to_owned()));
        self.sync(state, &uri, document).await?;
        match reply.wait(limit, signal).await {
            Ok(value) => Ok(Some(value)),
            // A server that stays silent about a file is not broken.
            Err(NoReply::Timeout | NoReply::Failed) => Ok(None),
            Err(NoReply::Aborted) => Err(Stop::Aborted),
        }
    }

    /// The messages the server publishes for this content; `None` when it gave none in time.
    pub(crate) fn check(
        self: Arc<Self>,
        file: PathBuf,
        (language_id, content): (&'static str, String),
        include_warnings: bool,
        signal: Abort,
    ) -> BoxFuture<'static, Option<Vec<DiagnosticItem>>> {
        let work = async move {
            let mut state = self.state.lock().await;
            if !self.usable(&mut state, &signal) {
                return Ok(None);
            }
            Ok(
                match self
                    .published(&mut state, &file, (language_id, &content), &signal)
                    .await
                {
                    Ok(raw) => {
                        state.succeed();
                        raw.map(|raw| {
                            let mut items = published_items(&file, &raw, self.spec.id);
                            items.retain(|item| {
                                include_warnings
                                    || item.severity != Some(DiagnosticSeverity::Warning)
                            });
                            items
                        })
                    }
                    Err(Stop::Aborted) => None,
                    Err(Stop::Broken) => {
                        state.record_failure();
                        None
                    }
                },
            )
        };
        let done = fl_base::task::detached("lsp-check", Box::pin(work));
        Box::pin(async move { done.await.ok().flatten() })
    }

    /// The answer to a request about the document; `None` when the server gave none.
    pub(crate) fn query(
        self: Arc<Self>,
        file: PathBuf,
        (language_id, content): (&'static str, String),
        method: String,
        params: Map<String, Value>,
        signal: Abort,
    ) -> BoxFuture<'static, Option<Value>> {
        let work = async move {
            let mut state = self.state.lock().await;
            if !self.usable(&mut state, &signal) {
                return Ok(None);
            }
            let answer = async {
                let warm = self.start(&mut state, &signal).await?;
                let uri = file_uri(&file);
                self.sync(&mut state, &uri, (language_id, &content)).await?;
                let mut full = Map::new();
                if method != "workspace/symbol" {
                    full.insert("textDocument".into(), json!({"uri": uri}));
                }
                full.extend(params);
                let limit = if warm { WARM_TIMEOUT } else { COLD_TIMEOUT };
                self.request(&mut state, &method, Value::Object(full), limit, &signal)
                    .await
            }
            .await;
            Ok(match answer {
                Ok(value) => {
                    state.succeed();
                    Some(value)
                }
                Err(Stop::Aborted) => None,
                Err(Stop::Broken) => {
                    state.record_failure();
                    None
                }
            })
        };
        let done = fl_base::task::detached("lsp-query", Box::pin(work));
        Box::pin(async move { done.await.ok().flatten() })
    }

    pub(crate) async fn dispose(&self) {
        self.disposed.store(true, Ordering::SeqCst);
        let peer = self.state.lock().await.peer.take();
        if let Some(peer) = peer {
            peer.end().await;
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests;
