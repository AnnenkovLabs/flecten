//! Everything one line remembers: threads, tasks, watches, its journal and counters.
//!
//! Changes are made under the lock of a `Book` and give back the write, already queued, to await
//! after the lock is released.

use std::path::Path;
use std::sync::{Arc, Mutex};

use fl_base::{Abort, Error, Result, hash, time, utf16};
use fl_proto_services::lines::{LinesLine, LinesTask, LinesThread, lines_session_id};
use futures_util::future::try_join_all;
use indexmap::IndexMap;
use serde_json::Value;

use super::files::{Files, Saving};
use super::ledger_threads::{is_open, thread_row};
use super::records::{Channels, DigestRecord, Journal, WatchRecord, check, typed, value};

/// A ledger shared by the parts of a line.
pub type Book = Arc<Mutex<Ledger>>;

/// A check of a watch that is running now.
#[derive(Debug, Clone)]
pub struct Scout {
    pub title: String,
    pub abort: Abort,
}

/// One stored document of a ledger.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedgerKey {
    Threads,
    Tasks,
    Watches,
    Journal,
    Channels,
    Digest,
}

fn list<T>(files: &Files, name: &str, parse: fn(Value) -> Result<T>) -> Result<Vec<T>> {
    match files.read(name)? {
        Some(Value::Array(rows)) => rows.into_iter().map(parse).collect(),
        Some(_) => Err(Error::invalid(format!("{name} is not a list"))),
        None => Ok(Vec::new()),
    }
}

/// The state of one line.
pub struct Ledger {
    pub files: Files,
    pub session_id: String,
    /// Replaced by the runtime when the person changes the line.
    pub line: LinesLine,
    pub threads: Vec<LinesThread>,
    pub tasks: Vec<LinesTask>,
    pub watches: Vec<WatchRecord>,
    pub journal: Vec<Journal>,
    pub channels: Channels,
    pub digest: Vec<DigestRecord>,
    /// The journal row of the turn that runs now.
    pub current: Option<String>,
    pub scouts: IndexMap<String, Scout>,
    /// Told of every change; called while the ledger is borrowed, so it must not lock the book.
    changed: Arc<dyn Fn() + Send + Sync>,
}

impl Ledger {
    /// Reads the folder of `line` below `root`.
    pub fn new(root: &Path, line: LinesLine, changed: Arc<dyn Fn() + Send + Sync>) -> Result<Self> {
        let files = Files::new(root.join(&line.id));
        let threads = list(&files, "threads.json", thread_row)?;
        let tasks = list(&files, "tasks.json", |row| {
            LinesTask::parse(row).map_err(|issue| Error::invalid(issue.to_string()))
        })?;
        let watches = list(&files, "watches.json", |row| {
            let mut record: WatchRecord = typed(row)?;
            record.watch = check(record.watch)?;
            Ok(record)
        })?;
        let journal = files
            .keyed("journal.jsonl", &|row| value(&Journal::parse(row)?))?
            .into_iter()
            .map(typed)
            .collect::<Result<_>>()?;
        let channels = match files.read("channels.json")? {
            Some(row) => typed(row)?,
            None => Channels::default(),
        };
        let digest = list(&files, "digest.json", typed::<DigestRecord>)?;
        Ok(Self {
            session_id: lines_session_id(&line.id),
            files,
            line,
            threads,
            tasks,
            watches,
            journal,
            channels,
            digest,
            current: None,
            scouts: IndexMap::new(),
            changed,
        })
    }

    /// The threads that are not done or cancelled.
    pub fn open(&self) -> impl Iterator<Item = &LinesThread> {
        self.threads.iter().filter(|thread| is_open(thread))
    }

    /// The journal row of the running turn.
    pub fn current(&self) -> Option<&Journal> {
        let id = self.current.as_deref()?;
        self.journal.iter().find(|entry| entry.id == id)
    }

    /// A journal row by id, to change it.
    pub fn entry_mut(&mut self, id: &str) -> Option<&mut Journal> {
        self.journal.iter_mut().find(|entry| entry.id == id)
    }

    /// Adds a journal row under a new id. Save `Journal` to keep it.
    pub fn entry(&mut self, mut row: Journal) -> Result<Journal> {
        row.entry.id = hash::uuid();
        row.entry.at = time::now_iso();
        row.entry.reason = utf16::head(&row.entry.reason, 300).to_owned();
        if let Some(note) = &mut row.entry.note {
            *note = utf16::head(note, 300).to_owned();
        }
        row.entry = check(row.entry)?;
        self.journal.push(row.clone());
        (self.changed)();
        Ok(row)
    }

    fn write(&self, key: LedgerKey) -> Result<Saving> {
        let (name, content) = match key {
            LedgerKey::Threads => ("threads.json", value(&self.threads)?),
            LedgerKey::Tasks => ("tasks.json", value(&self.tasks)?),
            LedgerKey::Watches => ("watches.json", value(&self.watches)?),
            LedgerKey::Channels => ("channels.json", value(&self.channels)?),
            LedgerKey::Digest => ("digest.json", value(&self.digest)?),
            LedgerKey::Journal => {
                let rows = self
                    .journal
                    .iter()
                    .map(|row| Ok((row.id.clone(), fl_base::json::stringify(&value(row)?))))
                    .collect::<Result<_>>()?;
                return Ok(self.files.update("journal.jsonl", rows));
            }
        };
        Ok(self.files.save(name, &content))
    }

    /// Queues the named documents for writing as they are now.
    pub fn save(&self, keys: &[LedgerKey]) -> Saving {
        (self.changed)();
        let writes: Result<Vec<_>> = keys.iter().map(|&key| self.write(key)).collect();
        Box::pin(async move {
            try_join_all(writes?).await?;
            Ok(())
        })
    }
}
