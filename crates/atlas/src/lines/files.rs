//! The files of Lines: whole documents replaced, logs appended to, writes in the order of calls.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use fl_base::fs::write_atomic;
use fl_base::{Abort, BoxFuture, Error, Result, Serializer, task};
use serde_json::Value;
use unicode_normalization::UnicodeNormalization;

/// A write already queued; awaiting it tells how it ended.
pub type Saving = BoxFuture<'static, Result<()>>;

const TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Default)]
struct State {
    /// The text last written or read per file, so an unchanged one is not rewritten.
    written: HashMap<String, String>,
    /// Per keyed log: the row of each id as it stands on disk.
    logged: HashMap<String, HashMap<String, String>>,
    /// Logs holding superseded rows or a cut-off line: the next append rewrites them whole.
    stale: HashSet<String>,
}

struct Inner {
    root: PathBuf,
    state: Mutex<State>,
}

impl Inner {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn write(&self, name: String, text: String) -> Result<()> {
        if self.state().written.get(&name) == Some(&text) {
            return Ok(());
        }
        // A failed write may or may not have replaced the file.
        self.state().written.remove(&name);
        let path = self.root.join(&name);
        let abort = Abort::timeout(TIMEOUT);
        write_atomic(&path, text.clone().into_bytes(), Some(0o600), &abort).await?;
        let mut state = self.state();
        state.stale.remove(&name);
        state.written.insert(name, text);
        Ok(())
    }

    async fn extend(&self, name: &str, added: String, whole: String) -> Result<()> {
        let path = self.root.join(name);
        let rewrite = {
            let mut state = self.state();
            state.written.remove(name);
            state.stale.contains(name) || !path.exists()
        };
        if rewrite {
            let abort = Abort::timeout(TIMEOUT);
            write_atomic(&path, whole.into_bytes(), Some(0o600), &abort).await?;
        } else if !added.is_empty() {
            // A failed append may leave half a line behind.
            self.state().stale.insert(name.to_owned());
            task::blocking(
                "append log",
                Box::new(move || append(&path, added.as_bytes())),
            )
            .await?;
        }
        self.state().stale.remove(name);
        Ok(())
    }
}

fn append(path: &Path, bytes: &[u8]) -> Result<()> {
    let write = || {
        let mut file = fs::OpenOptions::new().append(true).open(path)?;
        file.write_all(bytes)?;
        file.sync_all()
    };
    write().map_err(|error| Error::file("append", path, error))
}

fn read(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(Error::file("read", path, error)),
    }
}

fn parse(text: &str) -> Result<Value> {
    fl_base::json::from_str(text).map_err(|error| Error::invalid(error.to_string()))
}

fn lines(rows: &[String]) -> String {
    rows.iter().map(|row| format!("{row}\n")).collect()
}

/// One folder of Lines state. Clones share the queue and what is known about the files.
#[derive(Clone)]
pub struct Files {
    inner: Arc<Inner>,
    writes: Serializer,
}

impl Files {
    /// Files below `root`, which is created at the first write.
    pub fn new(root: PathBuf) -> Self {
        let inner = Arc::new(Inner {
            root,
            state: Default::default(),
        });
        Self {
            inner,
            writes: Serializer::new(),
        }
    }

    /// The folder.
    pub fn root(&self) -> &Path {
        &self.inner.root
    }

    /// A JSON document, or nothing when the file is absent.
    pub fn read(&self, name: &str) -> Result<Option<Value>> {
        let Some(text) = read(&self.inner.root.join(name))? else {
            return Ok(None);
        };
        let value = parse(&text)?;
        self.inner.state().written.insert(name.to_owned(), text);
        Ok(Some(value))
    }

    /// The rows of a log.
    pub fn rows(&self, name: &str) -> Result<Vec<Value>> {
        let Some(text) = read(&self.inner.root.join(name))? else {
            return Ok(Vec::new());
        };
        let mut rows: Vec<&str> = text.split('\n').collect();
        // A crash may cut the last line off; it is kept only if it is still whole.
        if let Some(tail) = rows.pop().filter(|tail| !tail.is_empty()) {
            self.inner.state().stale.insert(name.to_owned());
            if parse(tail).is_ok() {
                rows.push(tail);
            }
        }
        rows.into_iter()
            .filter(|row| !row.is_empty())
            .map(parse)
            .collect()
    }

    /// A log in which the last row of an id wins and keeps the place of the first. `normalize`
    /// gives each row the shape that `update` will write.
    pub fn keyed(
        &self,
        name: &str,
        normalize: &dyn Fn(Value) -> Result<Value>,
    ) -> Result<Vec<Value>> {
        let all = self.rows(name)?;
        let count = all.len();
        let mut latest = indexmap::IndexMap::new();
        for row in all {
            let row = normalize(row)?;
            let id = row["id"].as_str().unwrap_or_default().to_owned();
            latest.insert(id, row);
        }
        let mut state = self.inner.state();
        if latest.len() < count {
            state.stale.insert(name.to_owned());
        }
        let logged = latest
            .iter()
            .map(|(id, row)| (id.clone(), fl_base::json::stringify(row)))
            .collect();
        state.logged.insert(name.to_owned(), logged);
        Ok(latest.into_values().collect())
    }

    fn queue(&self, work: BoxFuture<'static, Result<()>>) -> Saving {
        self.writes.run("lines write", work, &Abort::new())
    }

    /// Appends the rows, each an id and its JSON, that are new or changed since last written.
    pub fn update(&self, name: &str, rows: Vec<(String, String)>) -> Saving {
        let inner = self.inner.clone();
        let name = name.to_owned();
        self.queue(Box::pin(async move {
            let changed: Vec<_> = {
                let state = inner.state();
                let logged = state.logged.get(&name);
                rows.iter()
                    .filter(|(id, text)| logged.and_then(|logged| logged.get(id)) != Some(text))
                    .cloned()
                    .collect()
            };
            let added: Vec<_> = changed.iter().map(|(_, text)| text.clone()).collect();
            let whole: Vec<_> = rows.into_iter().map(|(_, text)| text).collect();
            inner.extend(&name, lines(&added), lines(&whole)).await?;
            inner
                .state()
                .logged
                .entry(name)
                .or_default()
                .extend(changed);
            Ok(())
        }))
    }

    /// Appends the newest row of a log; `rows` is the whole log, for when it has to be rewritten.
    pub fn add(&self, name: &str, rows: &[Value]) -> Saving {
        let inner = self.inner.clone();
        let name = name.to_owned();
        let rows: Vec<_> = rows.iter().map(fl_base::json::stringify).collect();
        let added = lines(&rows[rows.len().saturating_sub(1)..]);
        let whole = lines(&rows);
        self.queue(Box::pin(
            async move { inner.extend(&name, added, whole).await },
        ))
    }

    /// Replaces a JSON document.
    pub fn save(&self, name: &str, value: &Value) -> Saving {
        self.write(name, format!("{}\n", fl_base::json::stringify(value)))
    }

    /// Replaces a whole log.
    pub fn log(&self, name: &str, rows: &[Value]) -> Saving {
        let rows: Vec<_> = rows.iter().map(fl_base::json::stringify).collect();
        self.write(name, lines(&rows))
    }

    fn write(&self, name: &str, text: String) -> Saving {
        let inner = self.inner.clone();
        let name = name.to_owned();
        self.queue(Box::pin(async move { inner.write(name, text).await }))
    }

    /// Resolves when everything queued so far is written.
    pub fn settled(&self) -> BoxFuture<'static, ()> {
        self.writes.settled()
    }
}

/// An id made from a title: lowercase words joined by hyphens, unlike the `existing` ones.
pub fn identifier(title: &str, existing: &[&str], max: usize) -> String {
    let mut base = String::new();
    for c in title.nfkd().flat_map(char::to_lowercase) {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            base.push(c);
        } else if !base.is_empty() && !base.ends_with('-') {
            base.push('-');
        }
    }
    if base.is_empty() {
        base.push_str("line");
    }
    let mut index = 1usize;
    loop {
        let suffix = match index {
            1 => String::new(),
            _ => format!("-{index}"),
        };
        let head = &base[..base.len().min(max.saturating_sub(suffix.len()))];
        let id = format!("{}{suffix}", head.strip_suffix('-').unwrap_or(head));
        if !existing.contains(&id.as_str()) {
            return id;
        }
        index += 1;
    }
}
