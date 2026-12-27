//! What the session logs of a project say about the work done in them.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use fl_base::strings::trim;
use fl_events::storage::SessionListOptions;
use fl_events::{Event, EventKind};
use fl_ports::SessionLogs;
use serde_json::Value;

const WRITE_TOOLS: [&str; 4] = ["write", "edit", "apply_patch", "notebook_edit"];
const PATCH_MARKS: [&str; 4] = [
    "*** Add File: ",
    "*** Update File: ",
    "*** Move to: ",
    "*** Delete File: ",
];
const MAX_PROMPTS: usize = 12;
const SESSIONS_SCANNED: u64 = 16;
const CACHED_SESSIONS: usize = 64;

/// What one session asked for and wrote.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SessionFacts {
    /// The request and later steering, oldest first.
    pub prompts: Vec<String>,
    /// Project-relative paths, in first-write order.
    pub files: Vec<String>,
}

/// A session that left files behind.
#[derive(Debug, Clone)]
pub(crate) struct SessionWork {
    pub id: String,
    pub title: String,
    pub updated_at: String,
    pub prompts: Vec<String>,
    /// Files it wrote that still exist.
    pub files: Vec<String>,
}

/// The session event inside worker and subagent envelopes.
fn leaf(kind: &EventKind) -> &EventKind {
    let inner = match kind {
        EventKind::WorkerEvent { event } => &event.kind,
        other => other,
    };
    match inner {
        EventKind::SubagentEvent { event, .. } => &event.kind,
        other => other,
    }
}

pub(crate) fn project_path(cwd: &Path, raw: &str) -> Option<String> {
    let raw_path = Path::new(raw);
    let relative = match raw_path.has_root() {
        true => raw_path
            .strip_prefix(cwd)
            .ok()?
            .to_string_lossy()
            .into_owned(),
        false => raw.to_owned(),
    };
    let path = crate::runner::checks::normalize_path(&relative);
    let outside =
        path.is_empty() || path == ".." || path.starts_with("../") || Path::new(&path).has_root();
    (!outside).then_some(path)
}

/// Paths a write tool call names in its arguments and in its result.
fn written_paths(args: &Value, data: Option<&Value>) -> Vec<String> {
    let mut paths = Vec::new();
    if let Some(path) = args["path"].as_str() {
        paths.push(path.to_owned());
    }
    for line in args["patch"].as_str().unwrap_or_default().split('\n') {
        if let Some(path) = PATCH_MARKS.iter().find_map(|mark| line.strip_prefix(mark)) {
            paths.push(trim(path).to_owned());
        }
    }
    let Some(data) = data else { return paths };
    paths.extend(data["path"].as_str().map(str::to_owned));
    for item in data["files"].as_array().into_iter().flatten() {
        let path = item.as_str().or_else(|| item["path"].as_str());
        paths.extend(path.map(str::to_owned));
    }
    paths
}

/// The requests and the files written with write tools, workers and subagents included.
/// shortcut: files changed through shell commands are not seen; add a snapshot diff if needed.
pub fn session_facts<'a>(cwd: &Path, events: impl IntoIterator<Item = &'a Event>) -> SessionFacts {
    let mut facts = SessionFacts::default();
    for event in events {
        let prompt = match &event.kind {
            EventKind::SessionStarted(started) => {
                Some((&started.prompt, started.internal == Some(true)))
            }
            EventKind::SteerApplied(steer) => Some((&steer.text, false)),
            _ => None,
        };
        if let Some((text, internal)) = prompt {
            let text = trim(text);
            let repeated = facts.prompts.last().is_some_and(|last| last == text);
            if !internal && !repeated && !text.is_empty() && facts.prompts.len() < MAX_PROMPTS {
                facts.prompts.push(text.to_owned());
            }
            continue;
        }
        let EventKind::ToolFinished { call, result } = leaf(&event.kind) else {
            continue;
        };
        if !result.ok || !WRITE_TOOLS.contains(&call.name.as_str()) {
            continue;
        }
        for raw in written_paths(&call.args, result.data.as_ref()) {
            if let Some(path) = project_path(cwd, &raw)
                && !facts.files.contains(&path)
            {
                facts.files.push(path);
            }
        }
    }
    facts
}

/// Reads a session log once per update: logs are long and the overview is asked for often.
pub(crate) struct SessionFactsReader {
    cwd: PathBuf,
    logs: Arc<dyn SessionLogs>,
    cache: Mutex<HashMap<String, (String, SessionFacts)>>,
}

impl SessionFactsReader {
    pub fn new(cwd: PathBuf, logs: Arc<dyn SessionLogs>) -> Self {
        Self {
            cwd,
            logs,
            cache: Mutex::default(),
        }
    }

    /// The facts of one session; an empty `stamp` always reads the log again.
    pub async fn facts(&self, id: &str, stamp: &str) -> SessionFacts {
        let cache = || self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((known, facts)) = cache().get(id)
            && !stamp.is_empty()
            && known == stamp
        {
            return facts.clone();
        }
        let events = self.logs.read(id).await.unwrap_or_default();
        let facts = session_facts(&self.cwd, events.iter().map(|timed| &timed.event));
        let mut cache = cache();
        if cache.len() >= CACHED_SESSIONS {
            cache.clear();
        }
        cache.insert(id.to_owned(), (stamp.to_owned(), facts.clone()));
        facts
    }

    /// Files of a session that are still on disk.
    pub fn existing(&self, facts: &SessionFacts) -> Vec<String> {
        facts
            .files
            .iter()
            .filter(|path| self.cwd.join(path).exists())
            .cloned()
            .collect()
    }

    /// Recent sessions that left files behind, newest first.
    pub async fn recent(&self, limit: usize) -> Vec<SessionWork> {
        let options = SessionListOptions {
            limit: Some(SESSIONS_SCANNED),
            ..Default::default()
        };
        let mut found = Vec::new();
        for item in self.logs.list(options).await.unwrap_or_default() {
            if found.len() >= limit {
                break;
            }
            let facts = self.facts(&item.id, &item.updated_at).await;
            let files = self.existing(&facts);
            if !files.is_empty() {
                found.push(SessionWork {
                    id: item.id,
                    title: item.title,
                    updated_at: item.updated_at,
                    prompts: facts.prompts,
                    files,
                });
            }
        }
        found
    }
}
