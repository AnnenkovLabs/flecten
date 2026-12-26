//! Which sessions the lines of this profile started.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use fl_base::fs::read_text;
use fl_base::{env, json};
use fl_events::event::{MessageOrigin, StartedByLine};
use fl_events::storage::SessionSummary;
use fl_events::{Event, EventKind};
use fl_proto_services::lines::{LINES_HOME_DIR, LinesTaskMode, lines_line_id};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Every tool call of every session asks, so the lists are read at most once in this time.
const FRESH: Duration = Duration::from_secs(1);
const MAX_LIST: u64 = 64 * 1024 * 1024;

/// A session as the list of chats shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListedSession {
    #[serde(flatten)]
    pub summary: SessionSummary,
    /// Set on a task of a line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<StartedByLine>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line_id: Option<String>,
}

/// Knows the tasks of lines, also after a restart: the lists of the lines name them.
pub struct LineOrigins {
    profile: Option<PathBuf>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// Sessions a line started whose first run has not begun.
    pending: HashMap<String, LinesTaskMode>,
    /// Sessions a line started here. The list of a linked server names its tasks only later.
    started: HashSet<String>,
    owners: Option<Owners>,
}

struct Owners {
    read_at: Instant,
    project: PathBuf,
    /// Session id to line id.
    lines: HashMap<String, String>,
}

#[derive(Deserialize)]
struct Line {
    id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Task {
    session_id: String,
    project: String,
}

impl LineOrigins {
    /// Reads the lists of the lines from the folder of the profile.
    pub fn new(profile: Option<PathBuf>) -> Self {
        Self {
            profile,
            state: Mutex::default(),
        }
    }

    /// The lines of the profile this process runs under.
    pub fn of_process() -> Self {
        let profile = env::product("PROFILE").map(|path| path.trim().to_owned());
        Self::new(profile.filter(|path| !path.is_empty()).map(PathBuf::from))
    }

    /// Remembers that a line starts this session, and how the task is to be done.
    pub fn delegate(&self, session_id: &str, mode: LinesTaskMode) {
        let mut state = self.lock();
        state.pending.insert(session_id.into(), mode);
        state.started.insert(session_id.into());
    }

    /// Marks the first run of a delegated session and gives the mode of its task.
    pub fn mark(&self, event: &mut Event) -> Option<LinesTaskMode> {
        let EventKind::SessionStarted(started) = &mut event.kind else {
            return None;
        };
        let mode = self.lock().pending.remove(&event.session_id)?;
        started.origin = Some(MessageOrigin::Line(StartedByLine::Lines));
        started.mode = Some(mode);
        Some(mode)
    }

    /// Whether the session is a task of a line.
    pub fn owns(&self, project: &Path, session_id: Option<&str>) -> bool {
        let Some(id) = session_id else {
            return false;
        };
        let mut state = self.lock();
        if state.started.contains(id) {
            return true;
        }
        let fresh =
            |owners: &Owners| owners.project == project && owners.read_at.elapsed() <= FRESH;
        if !state.owners.as_ref().is_some_and(fresh) {
            let lines = self.owners(project);
            let read_at = Instant::now();
            state.owners = Some(Owners {
                read_at,
                project: project.into(),
                lines,
            });
        }
        state
            .owners
            .as_ref()
            .is_some_and(|owners| owners.lines.contains_key(id))
    }

    /// Adds to each session the line that started it.
    pub fn list(&self, project: &Path, sessions: Vec<SessionSummary>) -> Vec<ListedSession> {
        let owners = if sessions.is_empty() {
            HashMap::new()
        } else {
            self.owners(project)
        };
        let listed = sessions.into_iter().map(|summary| {
            let line_id = owners.get(&summary.id).cloned();
            ListedSession {
                origin: line_id.as_ref().map(|_| StartedByLine::Lines),
                line_id,
                summary,
            }
        });
        listed.collect()
    }

    fn owners(&self, project: &Path) -> HashMap<String, String> {
        let mut owners = HashMap::new();
        let Some(home) = self
            .profile
            .as_ref()
            .map(|profile| profile.join(LINES_HOME_DIR))
        else {
            return owners;
        };
        for line in rows::<Line>(&home.join("lines.json")) {
            // The id names a folder.
            if lines_line_id(&line.id, "", "id").is_err() {
                continue;
            }
            for task in rows::<Task>(&home.join(&line.id).join("tasks.json")) {
                if Path::new(&task.project) == project {
                    owners.insert(task.session_id, line.id.clone());
                }
            }
        }
        owners
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The readable rows of a list. A damaged list must not take the chats of the project along.
fn rows<T: DeserializeOwned>(path: &Path) -> Vec<T> {
    let rows = read_text(path, MAX_LIST).and_then(|text| json::parse_as::<Vec<Value>>(&text));
    let rows = rows.unwrap_or_default().into_iter();
    rows.filter_map(|row| fl_base::json::from_value(row).ok())
        .collect()
}
