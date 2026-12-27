//! The Git panel of the editor: status, diff, staging and commit inside the open project.
//! Arguments never pass through a shell.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use fl_base::redact::redact;
use fl_base::{BoxFuture, Error, Result, strings, utf16};
use fl_git::git::{Binary, CommandResult, RunOptions, run};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::preview::preview_file;

const TIMEOUT: Duration = Duration::from_secs(15);
/// A commit runs hooks and may wait for a signing password; the Git panel of a chat gives as long.
const COMMIT_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const MAX_STATUS_BYTES: usize = 2 * 1024 * 1024;
const MAX_DIFF_BYTES: usize = 512 * 1024;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase")]
enum Command {
    Status,
    Diff { path: String, staged: bool },
    Stage { path: String },
    Unstage { path: String },
    Commit { message: String },
}

#[derive(Serialize)]
struct Entry {
    path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    original: Option<String>,
    index: char,
    worktree: char,
}

#[derive(Serialize, Default)]
struct Status {
    branch: String,
    entries: Vec<Entry>,
    repository: bool,
    /// Git had more changes than are listed.
    truncated: bool,
}

async fn git(cwd: &Path, args: &[&str], max_bytes: usize, limit: Duration) -> CommandResult {
    let mut all = vec!["--no-optional-locks", "--literal-pathspecs"];
    all.extend_from_slice(args);
    let options = RunOptions {
        max_bytes,
        ..RunOptions::default().timeout(limit)
    };
    run(Binary::Git, cwd, &all, &options).await
}

/// The output of a command that has to succeed, and whether there was more than fits. `cut` takes
/// what fits of a longer one.
async fn output(cwd: &Path, args: &[&str], max_bytes: usize, cut: bool) -> Result<(String, bool)> {
    checked(git(cwd, args, max_bytes, TIMEOUT).await, cut)
}

fn checked(result: CommandResult, cut: bool) -> Result<(String, bool)> {
    if result.missing {
        return Err(Error::invalid(
            "Git is not available. Install Git to use Source Control.",
        ));
    }
    if result.stopped == Some(fl_base::codes::TIMEOUT) {
        return Err(Error::invalid(
            "Git command timed out. Check repository status.",
        ));
    }
    if result.ok || (cut && result.truncated) {
        return Ok((result.stdout, result.truncated));
    }
    let said = redact(strings::trim(&result.stderr));
    Err(Error::invalid(if said.is_empty() {
        "Git command failed. Check repository status."
    } else {
        &said
    }))
}

/// The trimmed output, empty when the command fails.
async fn attempt(cwd: &Path, args: &[&str]) -> String {
    let result = git(cwd, args, MAX_STATUS_BYTES, TIMEOUT).await;
    if result.ok {
        strings::trim(&result.stdout).to_owned()
    } else {
        String::new()
    }
}

async fn prefix(cwd: &Path) -> Result<String> {
    let text = output(
        cwd,
        &["rev-parse", "--show-prefix"],
        MAX_STATUS_BYTES,
        false,
    )
    .await?
    .0;
    Ok(strings::trim(&text).to_owned())
}

fn entries(raw: &str, prefix: &str) -> Vec<Entry> {
    let mut records: Vec<&str> = raw.split('\0').collect();
    // A cut answer ends in the middle of an entry.
    if !raw.is_empty() && !raw.ends_with('\0') {
        records.pop();
    }
    let below = |path: &str| path.strip_prefix(prefix).unwrap_or(path).to_owned();
    let mut found = Vec::new();
    let mut records = records.into_iter();
    while let Some(record) = records.next() {
        let mut chars = record.chars();
        let (Some(index), Some(worktree), Some(_)) = (chars.next(), chars.next(), chars.next())
        else {
            continue;
        };
        let rest = chars.as_str();
        if rest.is_empty() {
            continue;
        }
        let path = below(rest);
        let renamed = [index, worktree]
            .iter()
            .any(|state| matches!(state, 'R' | 'C'));
        let original = renamed
            .then(|| records.next())
            .flatten()
            .filter(|original| !original.is_empty())
            .map(below);
        let top = path.split('/').next().unwrap_or_default();
        if !crate::INTERNAL_FOLDERS.contains(&top) {
            found.push(Entry {
                path,
                original,
                index,
                worktree,
            });
        }
    }
    found
}

async fn status(cwd: &Path) -> Result<Status> {
    if attempt(cwd, &["rev-parse", "--is-inside-work-tree"])
        .await
        .is_empty()
    {
        return Ok(Status::default());
    }
    let args = [
        "status",
        "--porcelain=v1",
        "-z",
        "--untracked-files=all",
        "--",
        ".",
    ];
    let (raw, truncated) = output(cwd, &args, MAX_STATUS_BYTES, true).await?;
    let entries = entries(&raw, &prefix(cwd).await?);
    let args = ["branch", "--show-current"];
    let mut branch =
        strings::trim(&output(cwd, &args, MAX_STATUS_BYTES, false).await?.0).to_owned();
    if branch.is_empty() {
        branch = attempt(cwd, &["rev-parse", "--short", "HEAD"]).await;
    }
    Ok(Status {
        branch,
        entries,
        repository: true,
        truncated,
    })
}

fn answer(status: Status) -> Result<Value> {
    serde_json::to_value(status).map_err(|error| Error::internal(error.to_string()))
}

async fn commit(cwd: &Path, message: &str, current: &Status) -> Result<()> {
    let message = strings::trim(message);
    if message.is_empty() || utf16::len(message) > 10_000 {
        return Err(Error::invalid(
            "A commit message needs 1 to 10000 characters.",
        ));
    }
    let prefix = prefix(cwd).await?;
    let visible: HashSet<String> = current
        .entries
        .iter()
        .filter(|entry| !matches!(entry.index, ' ' | '?'))
        .flat_map(|entry| std::iter::once(&entry.path).chain(&entry.original))
        .map(|path| format!("{prefix}{path}"))
        .collect();
    let args = ["diff", "--cached", "--name-only", "-z"];
    let (staged, _) = output(cwd, &args, MAX_STATUS_BYTES, false).await?;
    if staged
        .split('\0')
        .any(|path| !path.is_empty() && !visible.contains(path))
    {
        return Err(Error::invalid(
            "Staged changes include files outside the open project. Open the repository root to commit.",
        ));
    }
    let args = ["commit", "-m", message];
    checked(
        git(cwd, &args, MAX_STATUS_BYTES, COMMIT_TIMEOUT).await,
        false,
    )
    .map(drop)
}

async fn act(cwd: PathBuf, command: Command) -> Result<Value> {
    let current = status(&cwd).await?;
    if matches!(command, Command::Status) {
        return answer(current);
    }
    if !current.repository {
        return Err(Error::invalid("No Git repository in this folder."));
    }
    let (path, staged) = match &command {
        Command::Commit { message } => {
            commit(&cwd, message, &current).await?;
            return answer(status(&cwd).await?);
        }
        Command::Diff { path, staged } => (path, Some(*staged)),
        Command::Stage { path } | Command::Unstage { path } => (path, None),
        Command::Status => return answer(current),
    };
    let entry = current
        .entries
        .iter()
        .find(|entry| entry.path == *path)
        .ok_or_else(|| Error::invalid("Change no longer exists. Refresh Git status."))?;
    if let Some(staged) = staged {
        let (text, truncated) = if entry.index == '?' {
            let file = preview_file(cwd.clone(), entry.path.clone()).await?;
            (file.text, file.truncated)
        } else {
            let mut args = vec!["diff", "--no-ext-diff", "--no-textconv"];
            if staged {
                args.push("--cached");
            }
            args.extend(["--", &entry.path]);
            output(&cwd, &args, MAX_DIFF_BYTES, true).await?
        };
        let text = redact(&text);
        let text = utf16::head(&text, MAX_DIFF_BYTES);
        return Ok(
            json!({ "path": entry.path, "text": text, "staged": staged, "truncated": truncated }),
        );
    }
    let mut args = if matches!(command, Command::Stage { .. }) {
        vec!["add", "--"]
    } else if attempt(&cwd, &["rev-parse", "--verify", "HEAD"])
        .await
        .is_empty()
    {
        vec!["rm", "--cached", "--"]
    } else {
        vec!["restore", "--staged", "--"]
    };
    args.extend(entry.original.as_deref());
    args.push(&entry.path);
    output(&cwd, &args, MAX_STATUS_BYTES, false).await?;
    answer(status(&cwd).await?)
}

/// Runs `{action: "status" | "diff" | "stage" | "unstage" | "commit", ..}`. Every change is an
/// explicit action of the person.
pub fn workspace_git(cwd: PathBuf, input: Value) -> BoxFuture<'static, Result<Value>> {
    Box::pin(async move {
        let command: Command = crate::command(input, "Git command")?;
        if let Command::Diff { path, .. } | Command::Stage { path } | Command::Unstage { path } =
            &command
            && path.is_empty()
        {
            return Err(Error::invalid("Invalid file path"));
        }
        act(cwd, command).await
    })
}
