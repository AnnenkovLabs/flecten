//! The git state of a workspace as the environment block shows it.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::Duration;

use tokio::time::Instant;

use fl_base::BoxFuture;
use fl_base::git::{GitCall, GitEnvironment, run_git};
use fl_base::strings::{is_space, trim};

const GIT_TIMEOUT: Duration = Duration::from_millis(1_200);
const MAX_STATUS_LINES: usize = 15;
const MAX_LOG_LINES: usize = 5;
const MAX_REMEMBERED: usize = 64;

/// Branch, changes and last commits of a repository.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GitSnapshot {
    pub branch: String,
    pub default_branch: Option<String>,
    /// The first changed entries of `git status`; `None` when git could not tell.
    pub status_lines: Option<Vec<String>>,
    pub total_dirty: usize,
    pub recent_commits: Vec<String>,
}

static LAST: LazyLock<Mutex<HashMap<PathBuf, Option<GitSnapshot>>>> = LazyLock::new(Mutex::default);

/// The git state of `cwd`. With `reuse` the last snapshot is returned without running git, for a
/// chat whose prompt is frozen and never shows it.
pub fn collect_git_snapshot(cwd: &Path, reuse: bool) -> BoxFuture<'static, Option<GitSnapshot>> {
    let cwd = cwd.to_owned();
    Box::pin(async move {
        let last = || LAST.lock().unwrap_or_else(PoisonError::into_inner);
        if reuse && let Some(snapshot) = last().get(&cwd) {
            return snapshot.clone();
        }
        let snapshot = read(&cwd).await;
        let mut remembered = last();
        if remembered.len() >= MAX_REMEMBERED {
            remembered.clear();
        }
        remembered.insert(cwd, snapshot.clone());
        snapshot
    })
}

async fn read(cwd: &Path) -> Option<GitSnapshot> {
    if !cwd
        .ancestors()
        .take(16)
        .any(|folder| folder.join(".git").exists())
    {
        return None;
    }
    let git = fl_base::env::which("git")?.into_os_string();
    let mut environment: GitEnvironment = std::env::vars_os()
        .filter_map(|(key, value)| Some((key.into_string().ok()?, value)))
        .collect();
    environment.insert("GIT_OPTIONAL_LOCKS".to_owned(), OsString::from("0"));
    environment.insert("GIT_TERMINAL_PROMPT".to_owned(), OsString::from("0"));
    let log_limit = format!("-n{MAX_LOG_LINES}");
    let log_args = ["log", &log_limit, "--oneline", "--no-decorate"];
    let run = |args: &[&str]| {
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        let (git, environment) = (&git, &environment);
        async move {
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            let call = GitCall {
                deadline: Some(Instant::now() + GIT_TIMEOUT),
                ..GitCall::default()
            };
            let output = run_git(git, &args, cwd, environment, call).await.ok()?;
            (output.code == 0 && !output.timed_out)
                .then(|| output.text().trim_end_matches(is_space).to_owned())
        }
    };
    let (branch, head, status, log) = tokio::join!(
        run(&["rev-parse", "--abbrev-ref", "HEAD"]),
        run(&["symbolic-ref", "--short", "refs/remotes/origin/HEAD"]),
        run(&["status", "--porcelain=v1", "--untracked-files=normal"]),
        run(&log_args),
    );
    let branch = trim(&branch?).to_owned();
    if branch.is_empty() {
        return None;
    }
    let default_branch = head
        .and_then(|head| trim(&head).strip_prefix("origin/").map(str::to_owned))
        .filter(|name| !name.is_empty());
    let mut status_lines: Option<Vec<String>> = status.map(|status| {
        status
            .split('\n')
            .map(|line| line.replace('\r', ""))
            .filter(|line| !line.is_empty())
            .collect()
    });
    let total_dirty = status_lines.as_ref().map_or(0, Vec::len);
    if let Some(lines) = &mut status_lines {
        lines.truncate(MAX_STATUS_LINES);
    }
    let recent_commits = log
        .unwrap_or_default()
        .split('\n')
        .map(|line| trim(line).to_owned())
        .filter(|line| !line.is_empty())
        .take(MAX_LOG_LINES)
        .collect();
    Some(GitSnapshot {
        branch,
        default_branch,
        status_lines,
        total_dirty,
        recent_commits,
    })
}

/// The lines of the environment block.
pub fn format_git_snapshot(snapshot: &GitSnapshot) -> String {
    let default = snapshot
        .default_branch
        .as_ref()
        .filter(|name| **name != snapshot.branch)
        .map(|name| format!(" (default: {name})"))
        .unwrap_or_default();
    let mut lines = vec![format!("Git branch: {}{default}", snapshot.branch)];
    match &snapshot.status_lines {
        None => {}
        Some(_) if snapshot.total_dirty == 0 => lines.push("Git status: clean".to_owned()),
        Some(shown) => {
            let hidden = snapshot.total_dirty.saturating_sub(shown.len());
            let more = if hidden > 0 {
                format!(" (+{hidden} more)")
            } else {
                String::new()
            };
            lines.push(format!(
                "Git status ({} changed{more}):",
                snapshot.total_dirty
            ));
            lines.extend(shown.iter().map(|entry| format!("  {entry}")));
        }
    }
    if !snapshot.recent_commits.is_empty() {
        lines.push("Recent commits:".to_owned());
        lines.extend(
            snapshot
                .recent_commits
                .iter()
                .map(|commit| format!("  {commit}")),
        );
    }
    lines.join("\n")
}
