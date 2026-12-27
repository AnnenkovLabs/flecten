//! The state of the diagnostics of a session: the servers, the cache of fast checks and the
//! background checks.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use fl_base::{Abort, BoxFuture};
use fl_ports::DiagnosticItem;
use tokio::task::JoinHandle;

use crate::checkers::run_fast_native_check;
use crate::delta::compute_diagnostic_delta;
use crate::lsp::LspClient;
use crate::lsp_spec::{TS_MANIFESTS, project_root, resolve_lsp_spec};
use crate::tsserver::TsServerClient;

/// Whether language servers may run now.
pub type ServersAllowed = Arc<dyn Fn() -> bool + Send + Sync>;

pub(crate) const MAX_FILE_BYTES: u64 = 512 * 1024;
const MAX_CACHE_ENTRIES: usize = 128;
const MAX_PENDING: usize = 32;
const OTHER_EXTENSIONS: [&str; 18] = [
    "py", "json", "go", "rs", "sh", "bash", "c", "h", "cpp", "cc", "cxx", "hpp", "hh", "hxx",
    "svelte", "zig", "rb", "php",
];

pub(crate) fn supported(file: &Path) -> bool {
    let extension = crate::extension(file);
    let extension = extension.as_str();
    crate::JS_TS_EXTENSIONS.contains(&extension) || OTHER_EXTENSIONS.contains(&extension)
}

pub(crate) fn is_js_ts(file: &Path) -> bool {
    crate::JS_TS_EXTENSIONS.contains(&crate::extension(file).as_str())
}

pub(crate) fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The text of a regular file within the size limit.
pub(crate) async fn read(file: &Path) -> Option<String> {
    let info = tokio::fs::metadata(file).await.ok()?;
    if !info.is_file() || info.len() > MAX_FILE_BYTES {
        return None;
    }
    let bytes = tokio::fs::read(file).await.ok()?;
    let text = String::from_utf8_lossy(&bytes);
    Some(text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned())
}

/// A file, the hash of its text and what the fast check said of it.
type Checked = (PathBuf, [u8; 32], Vec<DiagnosticItem>);

pub(crate) struct Inner {
    pub(crate) cwd: PathBuf,
    pub(crate) servers_allowed: ServersAllowed,
    /// One `tsserver` for each project folder.
    pub(crate) tsservers: Mutex<HashMap<PathBuf, Arc<TsServerClient>>>,
    /// Language servers by their id and project folder.
    pub(crate) servers: Mutex<HashMap<(&'static str, PathBuf), Arc<LspClient>>>,
    /// Results of the fast check by file, oldest first, with the hash of the text.
    pub(crate) cache: Mutex<VecDeque<Checked>>,
    /// What a server last said of a file: new messages are told against it.
    pub(crate) baseline: Mutex<HashMap<PathBuf, Vec<DiagnosticItem>>>,
    /// The last background check of each file; the next one waits for it.
    pub(crate) checks: Mutex<HashMap<PathBuf, JoinHandle<()>>>,
    pub(crate) pending: Mutex<VecDeque<DiagnosticItem>>,
    pub(crate) has_server: OnceLock<bool>,
    pub(crate) closed: Abort,
}

impl Inner {
    /// The server of the file and the language id it takes for it.
    pub(crate) fn server_for(&self, file: &Path) -> Option<(Arc<LspClient>, &'static str)> {
        let spec = resolve_lsp_spec(&self.cwd, file)?;
        let mut servers = locked(&self.servers);
        if self.closed.is_aborted() {
            return None;
        }
        let language = spec.language_id;
        let client = servers
            .entry((spec.id, spec.root.clone()))
            .or_insert_with(|| LspClient::new(&spec.root.clone(), spec));
        Some((client.clone(), language))
    }

    /// The `tsserver` of the project of a JavaScript or TypeScript file, when it can run.
    pub(crate) fn tsserver_for(&self, file: &Path) -> Option<Arc<TsServerClient>> {
        if !is_js_ts(file) || self.closed.is_aborted() {
            return None;
        }
        let root = project_root(&self.cwd, file, &TS_MANIFESTS)?;
        let server = locked(&self.tsservers)
            .entry(root.clone())
            .or_insert_with(|| TsServerClient::new(&root, &self.cwd))
            .clone();
        server.is_available().then_some(server)
    }

    pub(crate) async fn inspect_server(
        &self,
        file: &Path,
        content: &str,
        saved: bool,
        signal: &Abort,
    ) -> Option<Vec<DiagnosticItem>> {
        if !(self.servers_allowed)() || self.closed.is_aborted() {
            return None;
        }
        let signal = Abort::any(&[signal.clone(), self.closed.clone()]);
        if let Some(server) = self.tsserver_for(file) {
            let found = server
                .check(file.to_owned(), content.to_owned(), signal.clone())
                .await;
            if found.is_some() {
                return found;
            }
        }
        let (server, language) = self.server_for(file)?;
        let document = (language, content.to_owned());
        server
            .check(file.to_owned(), document, false, saved, signal)
            .await
    }

    pub(crate) async fn inspect_fast(
        &self,
        file: &Path,
        signal: &Abort,
    ) -> Option<Vec<DiagnosticItem>> {
        let content = read(file).await?;
        Some(self.check_fast(file, &content, signal).await)
    }

    pub(crate) async fn check_fast(
        &self,
        file: &Path,
        content: &str,
        signal: &Abort,
    ) -> Vec<DiagnosticItem> {
        let hash = fl_base::hash::sha256(content.as_bytes());
        let cached = locked(&self.cache)
            .iter()
            .find(|(path, known, _)| path == file && *known == hash)
            .map(|(_, _, items)| items.clone());
        if let Some(items) = cached {
            return items;
        }
        let items = run_fast_native_check(file, content, &self.cwd, signal).await;
        // A check that was cut short says nothing about the text.
        if !signal.is_aborted() {
            let mut cache = locked(&self.cache);
            cache.retain(|(path, _, _)| path != file);
            if cache.len() >= MAX_CACHE_ENTRIES {
                cache.pop_front();
            }
            cache.push_back((file.to_owned(), hash, items.clone()));
        }
        items
    }

    /// Runs `work` after the background checks of this file that came before it.
    pub(crate) fn queue(&self, file: &Path, work: BoxFuture<'static, ()>) {
        let mut checks = locked(&self.checks);
        let previous = checks.remove(file);
        let task = fl_base::task::spawn(
            "diagnostics-background",
            Box::pin(async move {
                if let Some(previous) = previous {
                    let _ = previous.await;
                }
                work.await;
            }),
        );
        checks.insert(file.to_owned(), task);
    }

    /// Asks a server about the text before the change, so that old errors are not told as new.
    pub(crate) fn queue_baseline(self: &Arc<Self>, file: &Path, content: Option<String>) {
        if !(self.servers_allowed)()
            || self.closed.is_aborted()
            || locked(&self.baseline).contains_key(file)
        {
            return;
        }
        let Some(content) = content else {
            locked(&self.baseline).insert(file.to_owned(), Vec::new());
            return;
        };
        let inner = self.clone();
        let path = file.to_owned();
        self.queue(
            file,
            Box::pin(async move {
                // The text before the change: the disk may already hold the new one.
                let found = inner
                    .inspect_server(&path, &content, false, &Abort::new())
                    .await;
                if let Some(items) = found {
                    locked(&inner.baseline).entry(path).or_insert(items);
                }
            }),
        );
    }

    pub(crate) fn queue_check(self: &Arc<Self>, file: &Path) {
        if !(self.servers_allowed)() || self.closed.is_aborted() {
            return;
        }
        let inner = self.clone();
        let path = file.to_owned();
        self.queue(
            file,
            Box::pin(async move {
                let Some(content) = read(&path).await else {
                    return;
                };
                let found = inner
                    .inspect_server(&path, &content, true, &Abort::new())
                    .await;
                let Some(after) = found else {
                    return;
                };
                if inner.closed.is_aborted() {
                    return;
                }
                let before = locked(&inner.baseline).insert(path, after.clone());
                // Without an earlier answer this one is the baseline: nothing in it is known new.
                let Some(before) = before else {
                    return;
                };
                let mut pending = locked(&inner.pending);
                for item in compute_diagnostic_delta(&before, &after) {
                    if pending.len() >= MAX_PENDING {
                        pending.pop_front();
                    }
                    pending.push_back(item);
                }
            }),
        );
    }
}
