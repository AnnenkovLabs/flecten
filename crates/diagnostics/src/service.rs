//! The diagnostics of one session: a fast check while a tool writes, the servers in the
//! background.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use fl_base::json::JsonObject;
use fl_base::{Abort, BoxFuture, Error, Result, codes};
use fl_ports::{DiagnosticItem, DiagnosticSnapshot, FileDiagnostics};
use serde_json::Value;

use crate::availability::has_available_language_server;
use crate::checkers::has_fast_check;
use crate::delta::compute_diagnostic_delta;
use crate::inner::{Inner, MAX_FILE_BYTES, ServersAllowed, locked, read, supported};

/// The new diagnostics a write brings. Writes wait only for local syntax checks; `tsserver` and
/// language servers run behind them and their findings are drained between turns.
pub struct DiagnosticsService(Arc<Inner>);

impl DiagnosticsService {
    /// The service of the folder `cwd`. While `servers` answers false only the local checks run: a
    /// server is a program of the project or runs its build scripts, so the project must be trusted.
    pub fn new(cwd: &Path, servers: ServersAllowed) -> Self {
        Self(Arc::new(Inner {
            cwd: cwd.to_owned(),
            servers_allowed: servers,
            tsservers: Mutex::default(),
            servers: Mutex::default(),
            cache: Mutex::default(),
            baseline: Mutex::default(),
            checks: Mutex::default(),
            pending: Mutex::default(),
            has_server: OnceLock::new(),
            closed: Abort::new(),
        }))
    }
}

fn no_server(file: &Path) -> Error {
    Error::new(
        codes::NOT_FOUND,
        format!("No language server answers for {}", file.display()),
    )
}

impl FileDiagnostics for DiagnosticsService {
    fn before_write<'a>(
        &'a self,
        paths: &'a [PathBuf],
        signal: Abort,
    ) -> BoxFuture<'a, Result<DiagnosticSnapshot>> {
        Box::pin(async move {
            let mut snapshot = DiagnosticSnapshot::new();
            for file in paths.iter().filter(|file| supported(file)) {
                if signal.is_aborted() {
                    break;
                }
                let content = read(file).await;
                if let Some(content) = &content {
                    let items = self.0.check_fast(file, content, &signal).await;
                    snapshot.insert(file.clone(), items);
                }
                // An unreadable file that exists has no known state before the change.
                if content.is_some() || matches!(file.try_exists(), Ok(false)) {
                    self.0.queue_baseline(file, content);
                }
            }
            Ok(snapshot)
        })
    }

    fn after_write<'a>(
        &'a self,
        paths: &'a [PathBuf],
        before: DiagnosticSnapshot,
        signal: Abort,
    ) -> BoxFuture<'a, Result<Vec<DiagnosticItem>>> {
        Box::pin(async move {
            let mut delta = Vec::new();
            for file in paths.iter().filter(|file| supported(file)) {
                if signal.is_aborted() {
                    break;
                }
                if let Some(after) = self.0.inspect_fast(file, &signal).await {
                    let previous = before.get(file).map(Vec::as_slice).unwrap_or_default();
                    delta.extend(compute_diagnostic_delta(previous, &after));
                }
                self.0.queue_check(file);
            }
            Ok(delta)
        })
    }

    fn drain_pending(&self) -> Vec<DiagnosticItem> {
        locked(&self.0.pending).drain(..).collect()
    }

    fn has_language_server(&self) -> bool {
        (self.0.servers_allowed)()
            && *self
                .0
                .has_server
                .get_or_init(|| has_available_language_server(&self.0.cwd))
    }

    fn warmup(&self, paths: &[PathBuf]) {
        if !(self.0.servers_allowed)() {
            return;
        }
        for file in paths.iter().take(3).filter(|file| supported(file)) {
            let inner = self.0.clone();
            let path = file.clone();
            self.0.queue(
                file,
                Box::pin(async move {
                    let Some(content) = read(&path).await else {
                        return;
                    };
                    let found = inner
                        .inspect_server(&path, &content, false, &Abort::new())
                        .await;
                    if let Some(items) = found {
                        locked(&inner.baseline).insert(path, items);
                    }
                }),
            );
        }
    }

    fn inspect_file<'a>(
        &'a self,
        file: &'a Path,
        include_warnings: bool,
        signal: Abort,
    ) -> BoxFuture<'a, Result<Option<Vec<DiagnosticItem>>>> {
        Box::pin(async move {
            let inner = &self.0;
            let Some(content) = read(file).await else {
                return Ok(None);
            };
            if include_warnings
                && (inner.servers_allowed)()
                && let Some((server, language)) = inner.server_for(file)
            {
                let signal = Abort::any(&[signal.clone(), inner.closed.clone()]);
                let found = server
                    .check(
                        file.to_owned(),
                        (language, content.clone()),
                        true,
                        true,
                        signal,
                    )
                    .await;
                if found.is_some() {
                    return Ok(found);
                }
            }
            // Server answers depend on other files, so only the local check is cached.
            match inner.inspect_server(file, &content, true, &signal).await {
                Some(items) => Ok(Some(items)),
                // An empty list of a check that does not exist would read as "no errors".
                None if !has_fast_check(file) => Ok(None),
                None => Ok(Some(inner.check_fast(file, &content, &signal).await)),
            }
        })
    }

    fn query_lsp<'a>(
        &'a self,
        file: &'a Path,
        method: &'a str,
        params: JsonObject,
        signal: Abort,
    ) -> BoxFuture<'a, Result<Value>> {
        Box::pin(async move {
            let inner = &self.0;
            if !(inner.servers_allowed)() || signal.is_aborted() {
                return Err(no_server(file));
            }
            let Ok(info) = tokio::fs::metadata(file).await else {
                return Err(no_server(file));
            };
            if info.len() > MAX_FILE_BYTES {
                return Err(Error::invalid(format!(
                    "File is too large for the language server (limit 512 KB): {}",
                    file.display()
                )));
            }
            let Some(content) = read(file).await else {
                return Err(no_server(file));
            };
            let signal = Abort::any(&[signal, inner.closed.clone()]);
            if let Some((server, language)) = inner.server_for(file) {
                let answer = server
                    .query(
                        file.to_owned(),
                        (language, content.clone()),
                        method.to_owned(),
                        params.clone(),
                        signal.clone(),
                    )
                    .await;
                if let Some(answer) = answer {
                    return Ok(answer);
                }
            }
            if let Some(server) = inner.tsserver_for(file) {
                let answer = server
                    .query(file.to_owned(), content, method.to_owned(), params, signal)
                    .await;
                return answer.ok_or_else(|| no_server(file));
            }
            Err(no_server(file))
        })
    }

    fn dispose(&self) -> BoxFuture<'static, ()> {
        let inner = self.0.clone();
        Box::pin(async move {
            let servers: Vec<_> = {
                let mut servers = locked(&inner.servers);
                inner.closed.cancel();
                servers.drain().map(|(_, server)| server).collect()
            };
            let checks: Vec<_> = locked(&inner.checks).drain().collect();
            for (_, check) in checks {
                let _ = check.await;
            }
            let tsservers: Vec<_> = locked(&inner.tsservers).drain().collect();
            for (_, tsserver) in tsservers {
                tsserver.dispose().await;
            }
            for server in servers {
                server.dispose().await;
            }
            locked(&inner.cache).clear();
            locked(&inner.baseline).clear();
            locked(&inner.pending).clear();
        })
    }
}
