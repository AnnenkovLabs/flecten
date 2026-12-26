//! The journal of one session, open for writing.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_base::fs::{AppendFile, sync_directory};
use fl_base::redact::Redactor;
use fl_base::{BoxFuture, Error, Result, task, time};
use fl_events::Event;
use fl_events::storage::EventEnvelope;
use futures_util::FutureExt;
use futures_util::future::Shared;
use serde::Deserialize;
use serde::de::IgnoredAny;
use tokio::sync::oneshot;

use super::envelope::SCHEMA_VERSION;
use super::lines::{each_line, head};

/// Journals that this process has open.
static OPEN: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The right to write a journal, given back when it is dropped.
// shortcut: guards one writer in this process; the project lock keeps other processes out.
struct WriterGuard(PathBuf);

impl WriterGuard {
    fn take(path: &Path, session_id: &str) -> Result<Self> {
        if lock(&OPEN).insert(path.to_owned()) {
            return Ok(Self(path.to_owned()));
        }
        Err(Error::internal(format!(
            "event log for session {session_id} is already open"
        )))
    }
}

impl Drop for WriterGuard {
    fn drop(&mut self) {
        lock(&OPEN).remove(&self.0);
    }
}

/// Writes events in the order of the calls. The first failed write stops the log for good: a later
/// event would tell of a history that is not on the disk.
pub struct DurableEventLog {
    writer: Arc<Writer>,
    closing: Mutex<Option<Shared<BoxFuture<'static, Result<()>>>>>,
}

struct Writer {
    session_id: String,
    queue: Mutex<Queue>,
    /// Nothing once the log is closed.
    file: Mutex<Option<(AppendFile, WriterGuard)>>,
}

struct Queue {
    waiting: Vec<Entry>,
    /// A thread is at work and takes what waits when it is done.
    writing: bool,
    next_seq: u64,
    failure: Option<Error>,
    closed: bool,
}

/// An event to write, or nothing for a request to sync what is written.
struct Entry {
    envelope: Option<EventEnvelope>,
    sync: bool,
    done: oneshot::Sender<Result<()>>,
}

impl DurableEventLog {
    /// Opens the journal, or creates it, and continues its numbers.
    pub fn open(path: &Path, session_id: &str) -> BoxFuture<'static, Result<Self>> {
        let (path, session_id) = (path.to_owned(), session_id.to_owned());
        task::blocking(
            "journal open",
            Box::new(move || {
                let guard = WriterGuard::take(&path, &session_id)?;
                let next_seq = last_seq(&path)? + 1;
                let mut file = AppendFile::open(&path, Some(0o600))?;
                // An incomplete tail stays a damaged line of its own and never joins a new event.
                file.end_line()?;
                file.sync()?;
                path.parent().map_or(Ok(()), sync_directory)?;
                let queue = Queue {
                    waiting: Vec::new(),
                    writing: false,
                    next_seq,
                    failure: None,
                    closed: false,
                };
                Ok(Self {
                    writer: Arc::new(Writer {
                        session_id,
                        queue: Mutex::new(queue),
                        file: Mutex::new(Some((file, guard))),
                    }),
                    closing: Mutex::new(None),
                })
            }),
        )
    }

    /// Why the log stopped.
    pub fn last_error(&self) -> Option<Error> {
        lock(&self.writer.queue).failure.clone()
    }

    /// Writes an event with credentials masked. It takes its place now, whether or not the result
    /// is awaited; with `sync` the result means that the disk has it.
    pub fn append(&self, event: Event, sync: bool) -> BoxFuture<'static, Result<()>> {
        let session_id = &self.writer.session_id;
        if let Some(other) = event.session().filter(|id| id != session_id) {
            let message =
                format!("event session {other} does not match envelope session {session_id}");
            return failed(Error::invalid(message));
        }
        self.queue(Some(event), sync)
    }

    /// Resolves when everything so far is on the disk.
    pub fn flush(&self) -> BoxFuture<'static, Result<()>> {
        if let Some(closing) = lock(&self.closing).as_ref() {
            return closing.clone().boxed();
        }
        self.queue(None, true)
    }

    /// Writes what waits and closes the file. Later calls give the same result.
    pub fn close(&self) -> BoxFuture<'static, Result<()>> {
        let mut closing = lock(&self.closing);
        let closing = closing.get_or_insert_with(|| {
            let last = self.queue(None, true);
            let writer = Arc::clone(&self.writer);
            lock(&writer.queue).closed = true;
            let close = async move {
                let result = last.await;
                let file = lock(&writer.file).take();
                drop(file);
                result
            };
            task::detached("journal close", Box::pin(close)).shared()
        });
        closing.clone().boxed()
    }

    fn queue(&self, event: Option<Event>, sync: bool) -> BoxFuture<'static, Result<()>> {
        let (done, written) = oneshot::channel();
        let mut queue = lock(&self.writer.queue);
        if queue.closed {
            return failed(Error::internal("event log is closed"));
        }
        if let Some(failure) = &queue.failure {
            return failed(failure.clone());
        }
        let envelope = event.map(|event| {
            let seq = queue.next_seq;
            queue.next_seq += 1;
            EventEnvelope {
                seq,
                ts: time::now_iso(),
                schema_version: SCHEMA_VERSION,
                session_id: self.writer.session_id.clone(),
                event,
            }
        });
        queue.waiting.push(Entry {
            envelope,
            sync,
            done,
        });
        let written = Box::pin(async move {
            let lost = || Err(Error::internal("the event log stopped"));
            written.await.unwrap_or_else(|_| lost())
        });
        if !std::mem::replace(&mut queue.writing, true) {
            let writer = Arc::clone(&self.writer);
            let work = move || {
                writer.drain();
                Ok(())
            };
            drop(task::blocking("journal write", Box::new(work)));
        }
        written
    }
}

fn failed(error: Error) -> BoxFuture<'static, Result<()>> {
    Box::pin(std::future::ready(Err(error)))
}

impl Writer {
    /// Writes until nothing waits. Events that came together share one write and one sync.
    fn drain(&self) {
        loop {
            let (entries, failure) = {
                let mut queue = lock(&self.queue);
                if queue.waiting.is_empty() {
                    queue.writing = false;
                    return;
                }
                (std::mem::take(&mut queue.waiting), queue.failure.clone())
            };
            let result = failure.map_or_else(|| self.write(&entries), Err);
            if let Err(error) = &result {
                lock(&self.queue)
                    .failure
                    .get_or_insert_with(|| error.clone());
            }
            for entry in entries {
                let _ = entry.done.send(result.clone());
            }
        }
    }

    fn write(&self, entries: &[Entry]) -> Result<()> {
        let redactor = Redactor::new(&[]);
        let mut lines = String::new();
        for envelope in entries.iter().filter_map(|entry| entry.envelope.as_ref()) {
            lines.push_str(&redactor.string(&serde_json::to_string(envelope)?));
            lines.push('\n');
        }
        let mut file = lock(&self.file);
        let (file, _) = file
            .as_mut()
            .ok_or_else(|| Error::internal("event log is closed"))?;
        file.append(lines.as_bytes(), entries.iter().any(|entry| entry.sync))
    }
}

/// The highest number in a journal, also among events this version cannot read.
// shortcut: goes through the whole journal; keep the number beside it if opening gets slow.
fn last_seq(path: &Path) -> Result<u64> {
    #[derive(Deserialize)]
    struct Numbered {
        seq: Option<u64>,
        event: Option<IgnoredAny>,
        r#type: Option<IgnoredAny>,
    }
    let mut last = 0;
    each_line(path, &mut |number, line| {
        let seq = head(line).map(|head| head.seq).or_else(|| {
            let line: Numbered = fl_base::json::from_slice(line).ok()?;
            match line {
                Numbered {
                    seq,
                    event: Some(_),
                    ..
                } => seq,
                Numbered {
                    r#type: Some(_), ..
                } => Some(number),
                _ => None,
            }
        });
        last = last.max(seq.unwrap_or(0));
        Ok(())
    })?;
    Ok(last)
}
