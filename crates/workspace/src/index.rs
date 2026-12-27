//! The bounded list of the files and folders of a project.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use fl_base::{BoxFuture, Result, strings};
use serde::Serialize;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::time::{Instant, timeout_at};

use crate::ignore::{IGNORED_DIRECTORIES, is_ignored_path};

// ponytail: bounded startup index; add lazy folder expansion for larger workspaces.
const MAX_FILES: usize = 5000;
const MAX_DIRECTORIES: usize = 2000;
const MAX_ENTRIES: usize = 10_000;
const MAX_DEPTH: usize = 32;
const MAX_OUTPUT_BYTES: usize = 1024 * 1024;
const SCAN_TIME: Duration = Duration::from_millis(1500);

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct WorkspaceFileIndex {
    pub files: Vec<String>,
    pub directories: Vec<String>,
    /// The project is larger than what is listed.
    pub limited: bool,
}

/// Which files of a project are wanted: a search counts its limits over these alone.
pub(crate) type Wanted = std::sync::Arc<dyn Fn(&str) -> bool + Send + Sync>;

/// What git lists below `cwd/below`, or nothing where git cannot say.
async fn git_files(
    cwd: &Path,
    below: &str,
    wanted: &Wanted,
    deadline: Instant,
) -> Option<WorkspaceFileIndex> {
    let mut command = Command::new("git");
    command
        .args([
            // A setting of the folder must not start a program to list its files.
            "-c",
            "core.fsmonitor=false",
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "-z",
        ])
        .current_dir(cwd.join(below))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let mut child = command.spawn().ok()?;
    let mut output = child.stdout.take()?;
    let mut result = WorkspaceFileIndex::default();
    let mut pending = Vec::new();
    let mut chunk = vec![0; 16 * 1024];
    let mut total = 0;
    'read: loop {
        let count = match timeout_at(deadline, output.read(&mut chunk)).await {
            Err(_) => {
                result.limited = true;
                break;
            }
            Ok(Ok(0) | Err(_)) => break,
            Ok(Ok(count)) => count,
        };
        total += count;
        if total > MAX_OUTPUT_BYTES {
            result.limited = true;
            break;
        }
        pending.extend_from_slice(&chunk[..count]);
        let mut start = 0;
        while let Some(end) = pending[start..].iter().position(|&byte| byte == 0) {
            let path = String::from_utf8_lossy(&pending[start..start + end]);
            start += end + 1;
            let path = format!("{below}{path}");
            // A repository of its own is one record that ends in a slash.
            let folder = path.ends_with('/');
            if path.len() > below.len() && !is_ignored_path(&path) && (folder || wanted(&path)) {
                result.files.push(path);
            }
            if result.files.len() >= MAX_FILES {
                result.limited = true;
                break 'read;
            }
        }
        pending.drain(..start);
    }
    if result.limited {
        let _ = child.kill().await;
        return Some(result);
    }
    match timeout_at(deadline, child.wait()).await {
        Ok(Ok(status)) if status.success() => Some(result),
        Ok(_) => None,
        Err(_) => {
            result.limited = true;
            Some(result)
        }
    }
}

/// Takes out what git lists but is not a file on disk: what was deleted, and the folders of
/// submodules and nested repositories, which are returned to be listed on their own.
fn settle(cwd: &Path, files: &mut Vec<String>) -> Vec<String> {
    let mut repositories = Vec::new();
    files.retain(|path| {
        let path = path.trim_end_matches('/');
        let full = cwd.join(path);
        match full.symlink_metadata() {
            // Without its own `.git` git would answer with the project around it.
            Ok(info) if info.is_dir() => {
                if full.join(".git").exists() {
                    repositories.push(format!("{path}/"));
                }
                false
            }
            Ok(_) => true,
            Err(_) => false,
        }
    });
    repositories
}

/// Breadth first, so that empty folders and deep trees are bounded too.
fn walk(cwd: &Path, result: &mut WorkspaceFileIndex, wanted: Option<&Wanted>, deadline: Instant) {
    let mut queue = VecDeque::from([(String::new(), 0)]);
    let mut visited = 0;
    while let Some((folder, depth)) = queue.pop_front() {
        if Instant::now() >= deadline {
            result.limited = true;
            return;
        }
        let Ok(entries) = std::fs::read_dir(cwd.join(&folder)) else {
            result.limited = true;
            continue;
        };
        for entry in entries.flatten() {
            visited += 1;
            if visited > MAX_ENTRIES || Instant::now() >= deadline {
                result.limited = true;
                return;
            }
            let name = strings::lossy(entry.file_name().into_encoded_bytes());
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if IGNORED_DIRECTORIES.contains(&name.as_str()) || kind.is_symlink() {
                continue;
            }
            let path = if folder.is_empty() {
                name
            } else {
                format!("{folder}/{name}")
            };
            if kind.is_dir() {
                if result.directories.len() >= MAX_DIRECTORIES {
                    result.limited = true;
                    return;
                }
                result.directories.push(path.clone());
                if depth < MAX_DEPTH {
                    queue.push_back((path, depth + 1));
                } else {
                    result.limited = true;
                }
            } else if kind.is_file() && wanted.is_some_and(|wanted| wanted(&path)) {
                result.files.push(path);
                if result.files.len() >= MAX_FILES {
                    result.limited = true;
                    return;
                }
            }
        }
    }
}

/// The files git knows or, outside a repository, those found on disk, and the folders.
pub fn list_workspace_files(cwd: PathBuf) -> BoxFuture<'static, Result<WorkspaceFileIndex>> {
    list_wanted(cwd, std::sync::Arc::new(|_| true))
}

pub(crate) fn list_wanted(
    cwd: PathBuf,
    wanted: Wanted,
) -> BoxFuture<'static, Result<WorkspaceFileIndex>> {
    Box::pin(async move {
        let deadline = Instant::now() + SCAN_TIME;
        let git = git_files(&cwd, "", &wanted, deadline).await;
        let walk_files = git.is_none();
        let mut result = git.unwrap_or_default();
        let mut found = std::mem::take(&mut result.files);
        while !found.is_empty() {
            let root = cwd.clone();
            let (mut files, repositories) = crate::on_disk(move || {
                let repositories = settle(&root, &mut found);
                Ok((found, repositories))
            })
            .await?;
            result.files.append(&mut files);
            found = Vec::new();
            for below in repositories {
                if let Some(mut inner) = git_files(&cwd, &below, &wanted, deadline).await {
                    result.limited |= inner.limited;
                    found.append(&mut inner.files);
                }
            }
        }
        crate::on_disk(move || {
            if !result.limited {
                walk(&cwd, &mut result, walk_files.then_some(&wanted), deadline);
            }
            // The order the window sorts in.
            let order = |a: &String, b: &String| a.encode_utf16().cmp(b.encode_utf16());
            result.files.sort_by(order);
            // A file in a merge conflict is listed once per version.
            result.files.dedup();
            result.limited |= result.files.len() > MAX_FILES;
            result.files.truncate(MAX_FILES);
            result.directories.sort_by(order);
            Ok(result)
        })
        .await
    })
}
