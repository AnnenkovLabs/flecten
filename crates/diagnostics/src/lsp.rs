//! One language server, kept running; its requests go one after another.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::health::Health;
use crate::inner::read;
use crate::lsp_items::published_items;
use crate::lsp_spec::LspServerSpec;
use crate::peer::{NoReply, Peer, Want, file_uri};
use fl_base::{Abort, BoxFuture};
use fl_ports::{DiagnosticItem, DiagnosticSeverity};
use serde_json::{Map, Value, json};

const COLD_TIMEOUT: Duration = Duration::from_secs(15);
const WARM_TIMEOUT: Duration = Duration::from_secs(3);

/// A document the server holds: it answers from this text, never from the disk.
struct Document {
    file: PathBuf,
    version: i64,
    hash: [u8; 32],
}

#[derive(Default)]
struct State {
    peer: Option<Peer>,
    next_id: i64,
    documents: HashMap<String, Document>,
    health: Health,
}

pub(crate) struct LspClient {
    cwd: PathBuf,
    spec: LspServerSpec,
    state: tokio::sync::Mutex<State>,
    disposed: AtomicBool,
}

/// Why an operation gave nothing.
enum Stop {
    Aborted,
    /// The server ended or cannot be reached.
    Broken,
    Slow,
    /// The server said no; it is fine otherwise.
    Refused,
}

impl State {
    fn record(&mut self, why: &Stop) {
        let gone = match why {
            Stop::Broken => {
                self.health.fail();
                true
            }
            // A busy server keeps the project it has read; only a silent one goes.
            Stop::Slow => self.health.fail(),
            Stop::Aborted | Stop::Refused => false,
        };
        if gone {
            self.peer = None;
        }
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
        !self.disposed.load(Ordering::SeqCst) && !signal.is_aborted() && state.health.usable()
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
            NoReply::Timeout => Stop::Slow,
            NoReply::Refused => Stop::Refused,
            NoReply::Failed => Stop::Broken,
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
        state.documents.clear();
        let environment = self.spec.environment.as_deref();
        let peer = Peer::spawn(&self.spec.command, &self.cwd, environment);
        state.peer = Some(peer.map_err(|_| Stop::Broken)?);
        let params = json!({
            "processId": std::process::id(),
            "rootUri": file_uri(&self.cwd),
            "capabilities": {
                "textDocument": {"publishDiagnostics": {}, "synchronization": {"didSave": true}},
                "window": {"workDoneProgress": true},
            },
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

    /// Sends the whole text of the document.
    async fn sync(
        &self,
        state: &mut State,
        file: &Path,
        (language_id, content): (&str, &str),
    ) -> Result<(), Stop> {
        let uri = file_uri(file);
        let version = state.documents.get(&uri).map_or(0, |known| known.version) + 1;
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
        let document = Document {
            file: file.to_owned(),
            version,
            hash: fl_base::hash::sha256(content.as_bytes()),
        };
        state.documents.insert(uri, document);
        Ok(())
    }

    /// Brings the other open documents up to the disk: a command or git may have changed them.
    async fn refresh(&self, state: &mut State, asked: &Path) -> Result<(), Stop> {
        let mut gone = HashSet::new();
        let mut changed = Vec::new();
        for (uri, document) in &state.documents {
            if document.file == asked {
                continue;
            }
            match read(&document.file).await {
                Some(text) if fl_base::hash::sha256(text.as_bytes()) != document.hash => {
                    changed.push((document.file.clone(), text));
                }
                Some(_) => {}
                None => {
                    gone.insert(uri.clone());
                }
            }
        }
        for uri in gone {
            let params = json!({"textDocument": {"uri": uri}});
            self.notify(state, "textDocument/didClose", params).await?;
            state.documents.remove(&uri);
        }
        for (file, text) in changed {
            // Only an open document changes here, so no language id is sent.
            self.sync(state, &file, ("", &text)).await?;
        }
        Ok(())
    }

    /// `saved`: the content is what the disk holds, so the server may run its own build on it.
    async fn published(
        &self,
        state: &mut State,
        file: &Path,
        document: (&str, &str),
        saved: bool,
        signal: &Abort,
    ) -> Result<Option<Value>, Stop> {
        self.start(state, signal).await?;
        self.refresh(state, file).await?;
        let uri = file_uri(file);
        let limit = if state.documents.contains_key(&uri) {
            WARM_TIMEOUT
        } else {
            COLD_TIMEOUT
        };
        let Some(peer) = &state.peer else {
            return Err(Stop::Broken);
        };
        let progress = peer.progress.clone();
        progress.watch(file.to_owned());
        self.sync(state, file, document).await?;
        if saved {
            let params = json!({"textDocument": {"uri": uri}});
            self.notify(state, "textDocument/didSave", params).await?;
        }
        // A server that stays silent about a file is not broken.
        let found = progress.settled(Some(limit), signal).await;
        match signal.is_aborted() {
            true => Err(Stop::Aborted),
            false => Ok(found),
        }
    }

    /// The messages the server publishes for this content; `None` when it gave none in time.
    pub(crate) fn check(
        self: Arc<Self>,
        file: PathBuf,
        (language_id, content): (&'static str, String),
        include_warnings: bool,
        saved: bool,
        signal: Abort,
    ) -> BoxFuture<'static, Option<Vec<DiagnosticItem>>> {
        let work = async move {
            let mut state = self.state.lock().await;
            if !self.usable(&mut state, &signal) {
                return Ok(None);
            }
            Ok(
                match self
                    .published(&mut state, &file, (language_id, &content), saved, &signal)
                    .await
                {
                    Ok(raw) => {
                        state.health.succeed();
                        raw.map(|raw| {
                            let mut items = published_items(&file, &raw, self.spec.id);
                            items.retain(|item| {
                                include_warnings
                                    || item.severity != Some(DiagnosticSeverity::Warning)
                            });
                            items
                        })
                    }
                    Err(why) => {
                        state.record(&why);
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
                self.refresh(&mut state, &file).await?;
                let uri = file_uri(&file);
                self.sync(&mut state, &file, (language_id, &content))
                    .await?;
                // A server that still reads the project would answer with a part of it.
                if let Some(peer) = &state.peer
                    && (!warm || peer.progress.busy())
                {
                    let progress = peer.progress.clone();
                    progress.settled(None, &signal).await;
                }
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
                    state.health.succeed();
                    Some(value)
                }
                Err(why) => {
                    state.record(&why);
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
