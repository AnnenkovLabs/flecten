//! The index of the chats of a project, `sessions/index.json`, so that a listing opens no journal.
//! All reads and writes of one index go through one queue.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use fl_base::paths::{canonical_path, project_paths};
use fl_base::redact::Redactor;
use fl_base::strings::locale_compare;
use fl_base::{Abort, BoxFuture, KeyedSerializer, Result, fs, json, task, time};
use fl_events::storage::{MovedChat, SessionAttention, SessionSummary};
use fl_proto::check::ensure;
use fl_proto::{Issue, Validate};
use serde::{Deserialize, Serialize};
use tokio::task::JoinHandle;

use super::moved::moved_chat;
use super::scan::{scan_journal, session_ids};
use crate::concurrent::map_concurrent;

/// The version of the index file.
pub const SESSION_INDEX_VERSION: u32 = 2;
const MAX_INDEX: u64 = 512 * 1024 * 1024;
const FLUSH_AFTER: Duration = Duration::from_secs(2);

static QUEUES: LazyLock<KeyedSerializer> = LazyLock::new(KeyedSerializer::new);
static UNWRITTEN: LazyLock<Mutex<HashMap<PathBuf, Unwritten>>> = LazyLock::new(Mutex::default);

/// Changes that wait for the next write of an index.
#[derive(Default)]
struct Unwritten {
    sessions: HashMap<String, Delta>,
    timer: Option<JoinHandle<()>>,
}

/// What one session gained since its index was last written.
#[derive(Debug, Default)]
pub(crate) struct Delta {
    pub messages: u64,
    pub updated_at: Option<String>,
    pub waiting: Option<bool>,
    /// For a summary that has none yet.
    pub attention: Option<SessionAttention>,
}

fn unwritten() -> MutexGuard<'static, HashMap<PathBuf, Unwritten>> {
    UNWRITTEN.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Deserialize)]
struct IndexFile {
    version: u32,
    /// Absent in an index written before it kept what moved.
    #[serde(default)]
    marks: bool,
    sessions: Vec<SessionSummary>,
}

#[derive(Serialize)]
struct IndexBody<'a> {
    version: u32,
    marks: bool,
    sessions: &'a [SessionSummary],
}

/// Checks what the shape of a summary alone does not say.
pub fn check_summary(summary: &mut SessionSummary) -> Result<(), Issue> {
    let times = [
        ("createdAt", &summary.created_at),
        ("updatedAt", &summary.updated_at),
    ];
    for (key, at) in times {
        ensure(time::is_utc_datetime(at), "", key, "Invalid ISO datetime")?;
    }
    summary.started_by.validate("startedBy")
}

/// Where the index of the project in `cwd` is.
pub fn session_index_path(cwd: &Path) -> PathBuf {
    project_paths(cwd)
        .flecten
        .join("sessions")
        .join("index.json")
}

/// The index while its queue belongs to the caller.
pub struct SessionIndex {
    /// The folder of the sessions.
    pub(crate) sessions: PathBuf,
    /// The name of the project folder.
    pub(crate) project: String,
    path: PathBuf,
}

/// Work on the list of chats of one project.
pub type IndexWork = Box<dyn FnOnce(&SessionIndex) -> Result<()> + Send>;

/// Runs `work` while nothing else reads or writes the list of chats of this project. It takes its
/// place now and runs to its end, whether or not the result is awaited.
pub fn with_session_index(cwd: &Path, work: IndexWork) -> BoxFuture<'static, Result<()>> {
    in_turn(cwd, "session index", work)
}

pub(crate) fn in_turn<T: Send + 'static>(
    cwd: &Path,
    name: &'static str,
    work: impl FnOnce(&SessionIndex) -> Result<T> + Send + 'static,
) -> BoxFuture<'static, Result<T>> {
    match canonical_path(cwd) {
        Ok(root) => SessionIndex {
            path: session_index_path(&root),
            sessions: project_paths(&root).flecten.join("sessions"),
            project: cwd
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
        }
        .queued(name, work),
        Err(error) => Box::pin(std::future::ready(Err(error))),
    }
}

impl SessionIndex {
    fn queued<T: Send + 'static>(
        self,
        name: &'static str,
        work: impl FnOnce(&Self) -> Result<T> + Send + 'static,
    ) -> BoxFuture<'static, Result<T>> {
        let turn = QUEUES.turn(&self.path.to_string_lossy(), &Abort::new());
        let queued = async move {
            let turn = turn.await?;
            let work = move || {
                let result = work(&self);
                drop(turn);
                result
            };
            task::blocking(name, Box::new(work)).await
        };
        task::detached(name, Box::pin(queued))
    }

    /// Changes where a chat moved. A chat the index does not have is read from its mark later.
    pub fn keep_moved(&self, id: &str, moved: Option<MovedChat>) -> Result<()> {
        let Some(mut sessions) = self.read() else {
            return Ok(());
        };
        let Some(session) = sessions.iter_mut().find(|session| session.id == id) else {
            return Ok(());
        };
        session.moved = moved;
        self.write(sessions)
    }

    /// The indexed chats with the changes that are not written yet; nothing without a whole index.
    pub(crate) fn read(&self) -> Option<Vec<SessionSummary>> {
        let text = fs::read_text(&self.path, MAX_INDEX).ok()?;
        let file: IndexFile = json::parse_as(&text).ok()?;
        let mut sessions = file.sessions;
        let whole = file.version == SESSION_INDEX_VERSION
            && sessions
                .iter_mut()
                .all(|session| check_summary(session).is_ok());
        if !whole {
            return None;
        }
        if let Some(changes) = unwritten().get(&self.path) {
            for session in &mut sessions {
                if let Some(delta) = changes.sessions.get(&session.id) {
                    delta.apply(session);
                }
            }
        }
        if !file.marks {
            for session in &mut sessions {
                session.moved = moved_chat(&self.sessions.join(&session.id));
            }
            let _ = self.write(sessions.clone());
        }
        Some(sessions)
    }

    /// The chats to change and write back.
    pub(crate) fn load(&self) -> Result<Vec<SessionSummary>> {
        self.read().map_or_else(|| self.scan_all(), Ok)
    }

    /// Reads every journal. Slow, for an index that is missing or damaged.
    pub(crate) fn scan_all(&self) -> Result<Vec<SessionSummary>> {
        self.scan_these(&session_ids(&self.sessions)?)
    }

    pub(crate) fn scan_these(&self, ids: &[String]) -> Result<Vec<SessionSummary>> {
        let found = map_concurrent(ids, &|id| Ok(self.scan(id)))?;
        Ok(found.into_iter().flatten().collect())
    }

    pub(crate) fn scan(&self, id: &str) -> Option<SessionSummary> {
        scan_journal(&self.sessions, &self.project, id)
    }

    /// Replaces the index. `sessions` come from `read` or from the journals, so nothing is left
    /// to write after it.
    pub(crate) fn write(&self, mut sessions: Vec<SessionSummary>) -> Result<()> {
        sort_sessions(&mut sessions);
        let redactor = Redactor::new(&[]);
        sessions
            .iter_mut()
            .for_each(|session| mask(session, &redactor));
        let body = IndexBody {
            version: SESSION_INDEX_VERSION,
            marks: true,
            sessions: &sessions,
        };
        let mut text = serde_json::to_string_pretty(&body)?;
        text.push('\n');
        fs::write_atomic_sync(&self.path, text.as_bytes(), Some(0o600))?;
        if let Some(Unwritten {
            timer: Some(timer), ..
        }) = unwritten().remove(&self.path)
        {
            timer.abort();
        }
        Ok(())
    }

    /// Keeps a change that may wait, so the index is not rewritten and synced for every message.
    /// Every read here includes it. A crash loses at most the last two seconds of counts and
    /// times; the journal has them all.
    pub(crate) fn defer(&self, id: &str, change: Delta) {
        let mut unwritten = unwritten();
        let entry = unwritten.entry(self.path.clone()).or_default();
        let delta = entry.sessions.entry(id.to_owned()).or_default();
        delta.messages += change.messages;
        delta.updated_at = change.updated_at.or(delta.updated_at.take());
        delta.waiting = change.waiting.or(delta.waiting);
        delta.attention = change.attention.or(delta.attention);
        if entry.timer.is_some() {
            return;
        }
        let index = Self {
            sessions: self.sessions.clone(),
            project: self.project.clone(),
            path: self.path.clone(),
        };
        let flush = async move {
            tokio::time::sleep(FLUSH_AFTER).await;
            // A write aborts this timer, also the one the flush itself makes.
            drop(index.queued("session index flush", |index| {
                index.flush();
                Ok(())
            }));
        };
        entry.timer = Some(task::spawn("session index timer", Box::pin(flush)));
    }

    fn flush(&self) {
        let has_changes = unwritten().contains_key(&self.path);
        // No readable index, for one because the folder is gone: the next listing scans the
        // journals, and nothing here may bring the folder back.
        let written = has_changes.then(|| self.read().map(|sessions| self.write(sessions)));
        if !matches!(written, Some(Some(Err(_)))) {
            unwritten().remove(&self.path);
        } else if let Some(entry) = unwritten().get_mut(&self.path) {
            entry.timer = None;
        }
    }
}

impl Delta {
    fn apply(&self, session: &mut SessionSummary) {
        session.message_count += self.messages;
        if let Some(at) = self
            .updated_at
            .as_ref()
            .filter(|at| **at > session.updated_at)
        {
            session.updated_at.clone_from(at);
        }
        session.attention = session.attention.or(self.attention);
        if let (Some(attention), Some(waiting)) = (&mut session.attention, self.waiting) {
            attention.waiting = waiting;
        }
    }
}

/// Masks credentials in the texts of a user.
pub(crate) fn mask(session: &mut SessionSummary, redactor: &Redactor) {
    for text in [&mut session.title, &mut session.last_prompt] {
        if let std::borrow::Cow::Owned(masked) = redactor.text(text) {
            *text = masked;
        }
    }
}

/// The latest first; ids decide between equal times.
pub(crate) fn sort_sessions(sessions: &mut [SessionSummary]) {
    sessions.sort_by(|left, right| {
        let by_time = right.updated_at.cmp(&left.updated_at);
        by_time.then_with(|| locale_compare(&left.id, &right.id))
    });
}
