//! Work that Flamewake hands to a line or to a project, and the news that comes back.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use fl_base::json::JsonObject;
use fl_base::paths::read_project_index;
use fl_base::task;
use fl_base::watch::{Watcher, watch_path};
use fl_daemon_core::{Workspace, WorkspaceRegistry};
use fl_ports::{CommandInput, OnDrop};
use fl_proto_services::flamewake::FlamewakeDaemonAsk;
use indexmap::IndexMap;
use serde_json::{Value, json};

use super::follow::follow;
use crate::lines::LinesObserver;

pub(super) const LIMIT: Duration = Duration::from_secs(20);
pub(super) const NEWS: usize = 1500;

type Teller = Arc<dyn Fn(FlamewakeDaemonAsk) + Send + Sync>;

/// A chat that works on something the engine passed on.
pub(super) struct Run {
    pub(super) workspace: Arc<Workspace>,
    pub(super) _lease: OnDrop,
    pub(super) requests: HashSet<String>,
    pub(super) message: String,
    pub(super) worker: bool,
    /// News that waits for the answer to `pass`.
    pub(super) pending: Option<Vec<String>>,
    pub(super) over: bool,
    pub(super) from: String,
}

#[derive(Default)]
pub(super) struct State {
    started: bool,
    watcher: Option<Watcher>,
    pub(super) projects: IndexMap<String, PathBuf>,
    /// Line ids by name.
    pub(super) names: IndexMap<String, String>,
    pub(super) runs: HashMap<String, Run>,
    last: String,
}

pub(crate) struct Pass {
    profile: PathBuf,
    pub(super) registry: Arc<WorkspaceRegistry>,
    pub(super) lines: Arc<LinesObserver>,
    pub(super) send: Teller,
    state: Mutex<State>,
    pub(super) this: Weak<Pass>,
}

impl Pass {
    pub fn new(
        profile: PathBuf,
        registry: Arc<WorkspaceRegistry>,
        lines: Arc<LinesObserver>,
        send: Teller,
    ) -> Arc<Self> {
        Arc::new_cyclic(|this| Self {
            profile,
            registry,
            lines,
            send,
            state: Mutex::default(),
            this: this.clone(),
        })
    }

    pub(super) fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn start(&self) {
        let this = self.this.clone();
        let watcher = watch_path(
            &self.profile,
            false,
            Box::new(move |name| {
                if name.is_none_or(|name| name == "projects.json")
                    && let Some(this) = this.upgrade()
                {
                    this.read_projects();
                }
            }),
        );
        {
            let mut state = self.lock();
            state.started = true;
            state.watcher = watcher;
        }
        let this = self.this.clone();
        self.lines.set_on_home(Some(Arc::new(move || {
            if let Some(this) = this.upgrade() {
                this.home();
            }
        })));
        self.home();
    }

    pub fn stop(&self) {
        // The watcher joins its thread, which may wait for the lock: drop it outside.
        let watcher = {
            let mut state = self.lock();
            state.started = false;
            state.last.clear();
            state.watcher.take()
        };
        drop(watcher);
        self.lines.set_on_home(None);
    }

    fn read_projects(&self) {
        let Ok(index) = read_project_index(&self.profile) else {
            return;
        };
        let saved: Vec<_> = index
            .projects
            .into_iter()
            .filter(|project| project.location.is_none())
            .collect();
        let mut state = self.lock();
        let mut projects = IndexMap::new();
        for project in &saved {
            let twice = state.names.contains_key(&project.name)
                || saved
                    .iter()
                    .any(|other| other.path != project.path && other.name == project.name);
            let parent = project.path.parent().and_then(|path| path.file_name());
            let name = match (twice, parent) {
                (true, parent) => format!(
                    "{} ({})",
                    project.name,
                    parent.unwrap_or_default().to_string_lossy()
                ),
                (false, _) => project.name.clone(),
            };
            projects.insert(name, project.path.clone());
        }
        state.projects = projects;
        self.publish(&mut state);
    }

    fn publish(&self, state: &mut State) {
        let lines: Vec<String> = state.names.keys().cloned().collect();
        let projects: Vec<String> = state.projects.keys().cloned().collect();
        let next = json!([lines, projects]).to_string();
        if state.last == next {
            return;
        }
        state.last = next;
        (self.send)(FlamewakeDaemonAsk::Flecten { lines, projects });
    }

    fn home(&self) {
        let home = self.lines.home();
        self.lock().names.clear();
        self.read_projects();
        let Some(home) = home else { return };
        let asked = home.request(
            CommandInput::new("lines.state", JsonObject::new()),
            LIMIT,
            None,
        );
        let this = self.this.clone();
        task::spawn(
            "flamewake lines",
            Box::pin(async move {
                let Ok(line) = asked.await else { return };
                let Some(this) = this.upgrade() else { return };
                let current = this
                    .lines
                    .home()
                    .is_some_and(|now| Arc::ptr_eq(&now, &home));
                if this.lock().started
                    && current
                    && let Ok(state) = serde_json::from_str::<Value>(&line)
                {
                    this.update_lines(&state);
                }
            }),
        );
    }

    fn update_lines(&self, state: &Value) {
        let Some(lines) = state.get("lines").and_then(Value::as_array) else {
            return;
        };
        let names = lines.iter().filter_map(|entry| {
            let line = entry.get("line")?;
            let name = line.get("name")?.as_str()?;
            Some((name.to_owned(), line.get("id")?.as_str()?.to_owned()))
        });
        let names = names.collect();
        self.lock().names = names;
        self.read_projects();
    }

    /// One message of a workspace of this computer.
    pub fn observe(&self, workspace: &Arc<Workspace>, raw: &JsonObject) {
        let kind = raw.get("type").and_then(Value::as_str).unwrap_or_default();
        let home = self.lines.home();
        if kind == "lines.changed" && home.is_some_and(|home| Arc::ptr_eq(&home, workspace)) {
            if self.lock().started
                && let Some(state) = raw.get("state")
            {
                self.update_lines(state);
            }
            return;
        }
        let mut told: Vec<(String, String)> = Vec::new();
        let mut released = Vec::new();
        {
            let mut state = self.lock();
            if kind == "runtime.exhausted" {
                let ended: Vec<String> = state
                    .runs
                    .iter()
                    .filter(|(_, run)| Arc::ptr_eq(&run.workspace, workspace))
                    .map(|(id, _)| id.clone())
                    .collect();
                for id in ended {
                    if let Some(run) = state.runs.remove(&id) {
                        told.push((run.from.clone(), "The project stopped working.".into()));
                        released.push(run);
                    }
                }
            }
            if let Some(id) = raw.get("sessionId").and_then(Value::as_str)
                && let Some(run) = state.runs.get_mut(id)
                && Arc::ptr_eq(&run.workspace, workspace)
            {
                let (news, over) = follow(run, raw);
                for text in news {
                    match &mut run.pending {
                        Some(pending) => pending.push(text),
                        None => told.push((run.from.clone(), text)),
                    }
                }
                // A run that ends before `pass` is answered keeps its news for that answer.
                run.over |= over;
                if run.over && run.pending.is_none() {
                    released.extend(state.runs.remove(id));
                }
            }
        }
        // Leases end outside the lock.
        drop(released);
        for (from, text) in told {
            (self.send)(FlamewakeDaemonAsk::Told { from, text });
        }
    }
}
