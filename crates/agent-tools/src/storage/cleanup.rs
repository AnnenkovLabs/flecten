//! What `storage_cleanup` would remove, listed first so that nothing newer goes later.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use fl_base::paths::resolve_state_root;
use fl_base::redact::redact;
use fl_base::time::{now_ms, parse_iso};
use fl_base::{Error, Result, task};
use fl_checkpoints::{CheckpointStore, PruneOptions};
use fl_exec::sandbox::{SandboxManager, SandboxManagerOptions, SandboxState};
use fl_ports::{Checkpoints, ToolContext, is_session_id};
use serde::Deserialize;
use serde_json::json;

use super::measure::{Size, bytes, entries, measure, walk};
use crate::host::AgentHost;
use crate::worktree::sandboxes;

const DAY_MS: i64 = 86_400_000;

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Kind {
    Trash,
    Checkpoints,
    FinishedSandboxes,
    Logs,
    Caches,
}

#[derive(Debug, Clone)]
enum Remove {
    Files { files: Vec<PathBuf>, done: String },
    Folders { folders: Vec<PathBuf>, done: String },
    Checkpoints { cutoff: i64 },
    Sandboxes { ids: Vec<String> },
}

/// A listed removal waiting for its confirmed call.
#[derive(Debug, Clone)]
pub(crate) struct Cleanup {
    /// The chat that was shown the numbers.
    pub(super) chat: String,
    /// What goes and how much, named in the approval.
    pub(super) detail: String,
    pub(super) lost: &'static str,
    pub(super) count: usize,
    project: PathBuf,
    remove: Remove,
}

pub(super) struct Scope<'a> {
    pub(super) host: &'a AgentHost,
    pub(super) project: PathBuf,
    pub(super) older_than_days: u32,
    pub(super) context: &'a ToolContext,
    pub(super) deadline: Instant,
}

impl Scope<'_> {
    fn cutoff(&self) -> i64 {
        now_ms() - i64::from(self.older_than_days) * DAY_MS
    }

    fn planned(&self, detail: String, lost: &'static str, count: usize, remove: Remove) -> Cleanup {
        Cleanup {
            chat: self.context.owner_session().to_owned(),
            detail,
            lost,
            count,
            project: self.project.clone(),
            remove,
        }
    }
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    task::blocking("storage cleanup", Box::new(work)).await
}

/// Old files under `folders`.
async fn files(
    scope: &Scope<'_>,
    folders: Vec<PathBuf>,
    what: &str,
    lost: &'static str,
) -> Result<Cleanup> {
    let cutoff = scope.cutoff();
    let (signal, deadline) = (scope.context.signal.clone(), scope.deadline);
    let (files, size) = blocking(move || {
        let mut files = Vec::new();
        let mut size = Size::default();
        walk(folders, &signal, deadline, |path, info| {
            let modified = info.modified().map(fl_base::time::epoch_ms);
            if modified.is_ok_and(|modified| modified <= cutoff) {
                files.push(path);
                size.bytes += info.len();
            }
        })?;
        Ok((files, size))
    })
    .await?;
    let count = files.len();
    let detail = format!("{count} {what} ({})", bytes(size.bytes));
    let done = format!("Removed {count} {what}, {}.", bytes(size.bytes));
    Ok(scope.planned(detail, lost, count, Remove::Files { files, done }))
}

async fn trash(scope: &Scope<'_>) -> Result<Cleanup> {
    let root = resolve_state_root(&scope.project).join("trash");
    let cutoff = scope.cutoff() + 1;
    let (signal, deadline) = (scope.context.signal.clone(), scope.deadline);
    let (folders, size) = blocking(move || {
        let folders = fl_base::fs::expired_dirs(&root, cutoff, is_session_id)?;
        let mut size = Size::default();
        for folder in &folders {
            size.add(measure(folder, &signal, deadline)?);
        }
        Ok((folders, size))
    })
    .await?;
    let more = if size.partial { " or more" } else { "" };
    let what = format!("deleted chats in the trash ({}{more})", bytes(size.bytes));
    let names: Vec<_> = folders
        .iter()
        .filter_map(|folder| folder.file_name())
        .map(|name| name.to_string_lossy())
        .collect();
    let count = folders.len();
    let detail = format!("{count} {what}: {}", names.join(", "));
    let done = format!("Removed {count} {what}.");
    let remove = Remove::Folders { folders, done };
    Ok(scope.planned(detail, "Those chats cannot be restored.", count, remove))
}

async fn checkpoints(scope: &Scope<'_>) -> Result<Cleanup> {
    let cutoff = scope.cutoff();
    let store = CheckpointStore::new(&scope.project, None);
    let listed = match &scope.context.checkpoints {
        Some(checkpoints) => checkpoints.list().await?,
        None => Checkpoints::list(&store).await?,
    };
    let count = listed
        .iter()
        .filter(|entry| parse_iso(&entry.created_at).is_some_and(|at| at <= cutoff))
        .count();
    let detail = format!("{count} file checkpoints and the file copies only they use");
    Ok(scope.planned(
        detail,
        "Files can no longer be restored to those points.",
        count,
        Remove::Checkpoints { cutoff },
    ))
}

fn manager(project: &Path) -> SandboxManager {
    SandboxManager::new(SandboxManagerOptions {
        project: project.to_owned(),
        root: None,
        ports: None,
        trusted: None,
    })
}

async fn finished_sandboxes(scope: &Scope<'_>) -> Result<Cleanup> {
    let cutoff = scope.cutoff();
    let manager = manager(&scope.project);
    let mut ids = Vec::new();
    let mut named = Vec::new();
    let mut holding = 0;
    let mut size = Size::default();
    for item in sandboxes(scope.host).await? {
        let record = item.record;
        if record.state != SandboxState::Finished || record.created_at > cutoff {
            continue;
        }
        if !manager.removable(&record.id).await? {
            holding += 1;
            continue;
        }
        named.push(format!("{} on {}", record.id, record.branch));
        ids.push(record.id);
        let (signal, deadline) = (scope.context.signal.clone(), scope.deadline);
        let path = PathBuf::from(record.path);
        size.add(blocking(move || measure(&path, &signal, deadline)).await?);
    }
    let kept = if holding > 0 {
        format!(" {holding} more hold work that exists nowhere else and stay.")
    } else {
        String::new()
    };
    let more = if size.partial { " or more" } else { "" };
    let listed = if named.is_empty() {
        String::new()
    } else {
        format!(": {}", named.join(", "))
    };
    let count = ids.len();
    let detail = format!(
        "{count} finished sandboxes ({}{more}){listed}.{kept}",
        bytes(size.bytes)
    );
    Ok(scope.planned(
        detail,
        "Their folders, including files Git ignores there, are deleted.",
        count,
        Remove::Sandboxes { ids },
    ))
}

pub(super) async fn plan(kind: Kind, scope: Scope<'_>) -> Result<Cleanup> {
    let state = resolve_state_root(&scope.project);
    match kind {
        Kind::Trash => trash(&scope).await,
        Kind::Checkpoints => checkpoints(&scope).await,
        Kind::FinishedSandboxes => finished_sandboxes(&scope).await,
        Kind::Caches => {
            let lost = "They are downloaded again when needed.";
            files(&scope, vec![state.join("cache")], "cache files", lost).await
        }
        Kind::Logs => {
            let current = scope.context.owner_session().to_owned();
            let worker = format!("{current}_worker");
            let sessions = state.join("sessions");
            let folders = blocking(move || entries(&sessions)).await?;
            let folders = folders
                .into_iter()
                .filter(|folder| {
                    folder
                        .file_name()
                        .is_some_and(|name| name != current.as_str() && name != worker.as_str())
                })
                .map(|folder| folder.join("logs"))
                .collect();
            let lost = "Full tool output can no longer be opened; the chats themselves stay.";
            files(&scope, folders, "saved tool output logs", lost).await
        }
    }
}

fn gone(removed: std::io::Result<()>, path: &Path) -> Result<()> {
    match removed {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(Error::file("remove", path, error))
        }
        _ => Ok(()),
    }
}

impl Cleanup {
    pub(super) async fn run(self, host: &AgentHost, context: &ToolContext) -> Result<String> {
        let signal = context.signal.clone();
        match self.remove {
            Remove::Files { files, done } => {
                blocking(move || {
                    for file in files {
                        signal.check()?;
                        gone(fs::remove_file(&file), &file)?;
                    }
                    Ok(done)
                })
                .await
            }
            Remove::Folders { folders, done } => {
                blocking(move || {
                    for folder in folders {
                        signal.check()?;
                        gone(fs::remove_dir_all(&folder), &folder)?;
                    }
                    Ok(done)
                })
                .await
            }
            Remove::Checkpoints { cutoff } => {
                let options = PruneOptions {
                    keep: None,
                    max_age_ms: u64::try_from(now_ms() - cutoff).ok(),
                    max_bytes: None,
                };
                let store = CheckpointStore::new(&self.project, None);
                let result = store.prune(options, signal).await?;
                Ok(format!(
                    "Removed {} checkpoints and freed {}.",
                    result.removed.len(),
                    bytes(result.bytes_freed)
                ))
            }
            Remove::Sandboxes { ids } => {
                let mut lines = Vec::new();
                for id in ids {
                    signal.check()?;
                    // Without force: it is refused again if work appeared meanwhile.
                    lines.push(
                        match host.call("sandboxes.remove", json!({"id": id})).await {
                            Ok(_) => format!("Removed sandbox {id}."),
                            Err(error) => format!("Kept sandbox {id}: {}", redact(&error.message)),
                        },
                    );
                }
                Ok(lines.join("\n"))
            }
        }
    }
}
