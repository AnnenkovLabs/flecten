//! Lists of projects, chats and unfinished work across the projects of a line.

use std::path::Path;

use fl_atlas::lines::TaskOperation;
use fl_base::{Abort, Error, Result, paths};
use fl_events::storage::SessionSummary;
use fl_proto_services::atlas::AtlasUnfinished;
use futures_util::future::join_all;
use indexmap::IndexSet;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::json;

use crate::lock;
use crate::project::{Project, REQUEST};
use crate::tasks::{Tasks, field, in_scope};

const HEAD: &str = "| Project | Title | Session id | State | Last activity | Sandbox id |\n|---|---|---|---|---|---|\n";

/// A project of the line that a linked computer shares.
pub(crate) struct Shared {
    path: String,
    name: String,
    computer: String,
    online: bool,
}

#[derive(Deserialize)]
struct OpenWorkspace {
    cwd: String,
    projectless: bool,
    #[serde(default)]
    lines: bool,
}

async fn rows<T: DeserializeOwned>(project: &Project, kind: &str, name: &str) -> Result<Vec<T>> {
    let reply = project.send(kind, json!({})).await?;
    fl_base::json::from_value(field(&reply, name))
        .map_err(|error| Error::invalid(format!("Unexpected {name}: {error}")))
}

impl Tasks {
    /// The projects of the profile that belong to this line.
    pub(crate) fn saved_projects(&self) -> Result<Vec<(String, String)>> {
        let index = paths::read_project_index(&self.profile)?;
        let book = lock(&self.book);
        Ok(index
            .projects
            .into_iter()
            .filter(|project| Path::new(&project.path) != self.home)
            .map(|project| (project.path.to_string_lossy().into_owned(), project.name))
            .filter(|(path, _)| in_scope(&book.line, path))
            .collect())
    }

    pub(crate) async fn shared_projects(&self, signal: &Abort) -> Result<Vec<Shared>> {
        let computers = self.computers(signal).await?;
        let book = lock(&self.book);
        Ok(computers
            .into_iter()
            .flat_map(|computer| {
                let (name, online) = (computer.name, computer.online);
                computer.projects.into_iter().map(move |project| Shared {
                    path: project.path,
                    name: project.name,
                    computer: name.clone(),
                    online,
                })
            })
            .filter(|project| in_scope(&book.line, &project.path))
            .collect())
    }

    async fn open_projects(&self, signal: &Abort) -> Result<Vec<String>> {
        #[derive(Deserialize)]
        struct Reply {
            workspaces: Vec<OpenWorkspace>,
        }
        let path = "/v1/workspaces".to_owned();
        let signal = signal.with_timeout(REQUEST);
        let reply = self.deps.daemon.call("GET", path, None, signal).await?;
        let reply: Reply = fl_base::json::from_value(reply)
            .map_err(|error| Error::invalid(format!("Unexpected workspaces: {error}")))?;
        let book = lock(&self.book);
        Ok(reply
            .workspaces
            .into_iter()
            .filter(|open| !open.lines && !open.projectless && in_scope(&book.line, &open.cwd))
            .map(|open| open.cwd)
            .collect())
    }

    async fn unfinished(&self, path: &str, signal: &Abort) -> Result<Vec<String>> {
        let project = self.connect(path, signal).await?;
        let items: Vec<AtlasUnfinished> = rows(&project, "atlas.unfinished", "items").await?;
        Ok(items
            .iter()
            .map(|item| {
                let AtlasUnfinished {
                    title,
                    session_id,
                    state,
                    place,
                    ..
                } = item;
                format!(
                    "- {path}: {title} ({session_id}, {}) {place}",
                    state.as_str()
                )
            })
            .collect())
    }

    async fn sessions(&self, path: &str, signal: &Abort) -> Result<Vec<String>> {
        let project = self.connect(path, signal).await?;
        let sessions: Vec<SessionSummary> = rows(&project, "sessions.list", "sessions").await?;
        let books = (self.deps.books)();
        Ok(sessions
            .into_iter()
            .map(|session| {
                let owned = books.iter().find_map(|book| {
                    let ledger = lock(book);
                    let task = ledger
                        .tasks
                        .iter()
                        .find(|task| task.project == path && task.session_id == session.id)?;
                    let other = !std::sync::Arc::ptr_eq(book, &self.book);
                    Some((task.clone(), other.then(|| ledger.line.name.clone())))
                });
                let (task, by) = owned.unzip();
                let title = task.as_ref().map_or(&session.title, |task| &task.title);
                let by = by.flatten();
                let by = by.map_or(String::new(), |name| format!(" (started by {name})"));
                let state = match (&task, session.running, session.stop_reason) {
                    (Some(task), _, _) => task.state.as_str(),
                    (None, Some(true), _) => "running",
                    (None, _, Some(reason)) => reason.as_str(),
                    _ => "idle",
                };
                let sandbox = task.as_ref().and_then(|task| task.sandbox_id.as_deref());
                format!(
                    "| {path} | {title}{by} | {} | {state} | {} | {} |",
                    session.id,
                    session.updated_at,
                    sandbox.unwrap_or_default(),
                )
            })
            .collect())
    }

    /// `projects`, `list` and `unfinished`.
    pub(crate) async fn look(
        &self,
        operation: TaskOperation,
        project: Option<&str>,
        signal: &Abort,
    ) -> Result<String> {
        let saved = self.saved_projects()?;
        let shared = self.shared_projects(signal).await?;
        if operation == TaskOperation::Projects {
            let own = saved
                .iter()
                .map(|(path, name)| format!("- {name}: {path} (server)"));
            let far = shared.iter().map(|project| {
                let Shared {
                    path,
                    name,
                    computer,
                    online,
                } = project;
                let state = if *online { "online" } else { "offline" };
                format!("- {name}: {path} (on {computer}, {state})")
            });
            let all: Vec<_> = own.chain(far).collect();
            return Ok(match all.is_empty() {
                true => "None.".to_owned(),
                false => all.join("\n"),
            });
        }
        if let Some(project) = project.filter(|project| !project.is_empty()) {
            self.check(project, None, None)?;
        }
        let open = self.open_projects(signal).await?;
        let online = shared
            .into_iter()
            .filter(|project| project.online)
            .map(|project| project.path);
        let listing = operation == TaskOperation::List;
        let only = project.filter(|project| listing && !project.is_empty());
        let places: IndexSet<String> = match only {
            Some(project) => IndexSet::from([project.to_owned()]),
            None if listing => saved
                .into_iter()
                .map(|(path, _)| path)
                .chain(open)
                .chain(online)
                .collect(),
            None => open.into_iter().chain(online).collect(),
        };
        let found = join_all(places.iter().map(|path| async move {
            let rows = match listing {
                true => self.sessions(path, signal).await,
                false => self.unfinished(path, signal).await,
            };
            (path, rows)
        }))
        .await;
        signal.check()?;
        let mut lines = Vec::new();
        let mut failed = Vec::new();
        for (path, rows) in found {
            match rows {
                Ok(rows) => lines.extend(rows),
                Err(error) if only.is_some() => return Err(error),
                // One folder that is gone must not hide the other projects.
                Err(error) => failed.push(format!("Could not read {path}: {}", error.message)),
            }
        }
        let head = if listing { HEAD } else { "" };
        let mut text = format!("{head}{}", lines.join("\n"));
        if !failed.is_empty() {
            text = format!("{}\n\n{}", text.trim_end(), failed.join("\n"));
        }
        Ok(text.trim_start().to_owned())
    }
}
