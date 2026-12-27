//! What the repository of a folder looks like now.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use fl_base::{BoxFuture, Result, task};
use fl_proto_services::git::{GitFile, GitHubAccess, GitOperation, GitRemote, GitStatus};

use super::changes::{Change, changed_files, numstat, untracked_lines};
use super::origin::through_ssh_config;
use super::{
    Binary, GitDirs, RunOptions, Upstream, default_branch, git_dirs, git_error, parse_origin,
    repo_top, run, selected_remote,
};

const FILE_LIMIT: usize = 2000;

const UNTRACKED_LIMIT: usize = 200;

/// The merge, rebase, cherry-pick or revert that waits in a git folder.
pub fn git_operation(dir: &Path) -> Option<GitOperation> {
    let markers = [
        ("MERGE_HEAD", GitOperation::Merge),
        ("rebase-merge", GitOperation::Rebase),
        ("rebase-apply", GitOperation::Rebase),
        ("CHERRY_PICK_HEAD", GitOperation::CherryPick),
        ("REVERT_HEAD", GitOperation::Revert),
    ];
    let found = markers
        .into_iter()
        .find(|(path, _)| dir.join(path).exists());
    found.map(|(_, operation)| operation)
}

async fn count(cwd: &Path, args: &[&str], options: &RunOptions) -> u64 {
    let args: Vec<&str> = ["rev-list", "--count"]
        .into_iter()
        .chain(args.iter().copied())
        .collect();
    let result = run(Binary::Git, cwd, &args, options).await;
    result
        .ok
        .then(|| result.stdout.trim().parse().ok())
        .flatten()
        .unwrap_or(0)
}

/// The state of a folder together with what an action on it needs.
#[derive(Debug, Clone)]
pub struct GitState {
    /// `sandbox`, `access` and `pull` are for the caller to fill.
    pub status: GitStatus,
    /// Every changed file, also those over the limit of the status.
    pub files: Vec<GitFile>,
    /// Absent outside a repository.
    pub top: Option<PathBuf>,
    pub dirs: Option<GitDirs>,
    pub remote: Option<String>,
    pub upstream: Option<Upstream>,
    /// Git printed more than was read.
    pub incomplete: bool,
}

fn outside(cwd: &Path) -> GitStatus {
    GitStatus {
        repository: false,
        cwd: cwd.to_string_lossy().into_owned(),
        branch: None,
        default_branch: None,
        remote: None,
        has_remote: false,
        has_upstream: false,
        ahead: 0,
        behind: 0,
        ahead_of_default: 0,
        files: Vec::new(),
        truncated: false,
        insertions: 0,
        deletions: 0,
        operation: None,
        sandbox: None,
        access: GitHubAccess::NoRemote,
        pull: None,
    }
}

async fn counted(top: PathBuf, mut changes: Vec<Change>, diff: String) -> Result<Vec<GitFile>> {
    task::blocking(
        "count changed lines",
        Box::new(move || {
            let counts = numstat(&diff);
            let mut untracked = 0;
            for change in &mut changes {
                let file = &mut change.file;
                let mut read = false;
                if change.untracked {
                    read = untracked < UNTRACKED_LIMIT;
                    untracked += 1;
                }
                (file.insertions, file.deletions) = if read {
                    untracked_lines(&top.join(&file.path))
                } else {
                    counts.get(file.path.as_str()).copied().unwrap_or_default()
                };
            }
            Ok(changes.into_iter().map(|change| change.file).collect())
        }),
    )
    .await
}

pub fn read_git_state<'a>(
    cwd: &'a Path,
    options: &'a RunOptions,
) -> BoxFuture<'a, Result<GitState>> {
    Box::pin(async move {
        let mut status = outside(cwd);
        let top = repo_top(cwd, options).await;
        let dirs = match &top {
            Some(top) => git_dirs(top, options).await,
            None => None,
        };
        let (Some(top), Some(dirs)) = (top, dirs) else {
            options.signal.check()?;
            // With a repository on the disk, the failure is git's to explain, not an absence.
            let there =
                |folder: &Path| folder.join(".git/HEAD").exists() || folder.join(".git").is_file();
            if cwd.ancestors().any(there) {
                let args = ["rev-parse", "--show-toplevel"];
                let found = run(Binary::Git, cwd, &args, options).await;
                if !found.ok {
                    return Err(git_error(&found));
                }
            }
            let (files, top, dirs, remote, upstream) = Default::default();
            let state = GitState {
                status,
                files,
                top,
                dirs,
                remote,
                upstream,
                incomplete: false,
            };
            return Ok(state);
        };
        let args = [
            "status",
            "--porcelain=v2",
            "--branch",
            "--ahead-behind",
            "--renames",
            "-z",
            "--untracked-files=all",
        ];
        let output = run(Binary::Git, &top, &args, options).await;
        if !output.ok {
            return Err(git_error(&output));
        }
        let mut fields: Vec<&str> = output.stdout.split('\0').collect();
        fields.pop();
        let headers: HashMap<&str, &str> = fields
            .iter()
            .filter_map(|field| field.strip_prefix("# ")?.split_once(' '))
            .collect();
        let branch = headers
            .get("branch.head")
            .filter(|head| **head != "(detached)")
            .copied();
        let has_head = headers
            .get("branch.oid")
            .is_some_and(|oid| *oid != "(initial)");
        let selected = selected_remote(&top, branch, options).await?;
        let remote = selected.remote.as_deref();
        let url = async {
            let remote = remote?;
            let args = ["remote", "get-url", "--", remote];
            Some(run(Binary::Git, &top, &args, options).await)
        };
        let diff = async {
            let args = [
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                "--find-renames",
                "--numstat",
                "-z",
                "HEAD",
                "--",
            ];
            match has_head {
                true => run(Binary::Git, &top, &args, options).await.stdout,
                false => String::new(),
            }
        };
        let (base, url, diff) = tokio::join!(
            default_branch(&top, &dirs.common, remote, &options.signal),
            url,
            diff
        );
        let base = base?;
        let (plus, minus) = headers
            .get("branch.ab")
            .and_then(|counts| counts.split_once(' '))
            .unwrap_or_default();
        let sign = |text: &str| {
            text.get(1..)
                .and_then(|number| number.parse().ok())
                .unwrap_or(0)
        };
        let ahead = async {
            if !plus.is_empty() {
                sign(plus)
            } else if selected.upstream.is_none() && selected.has_remote && has_head {
                count(&top, &["HEAD", "--not", "--remotes"], options).await
            } else {
                0
            }
        };
        let ahead_of_default = async {
            match (remote, &base) {
                (Some(remote), Some(base)) if has_head => {
                    let range = format!("refs/remotes/{remote}/{base}..HEAD");
                    count(&top, &[&range], options).await
                }
                _ => 0,
            }
        };
        let (ahead, ahead_of_default) = tokio::join!(ahead, ahead_of_default);
        let files = counted(top.clone(), changed_files(&fields), diff).await?;
        status.repository = true;
        status.branch = branch.map(str::to_owned);
        status.default_branch = base;
        let url = url.filter(|url| url.ok);
        let parsed = url.as_ref().and_then(|url| parse_origin(&url.stdout));
        if let (Some(url), Some(origin), Some(name)) = (url, parsed, remote) {
            let origin = through_ssh_config(&top, &url.stdout, origin, options).await;
            status.remote = Some(GitRemote {
                name: name.to_owned(),
                host: origin.host,
                repo: origin.repo,
            });
        }
        status.has_remote = selected.has_remote;
        status.has_upstream =
            selected.upstream.is_some() || headers.contains_key("branch.upstream");
        status.ahead = ahead;
        status.behind = sign(minus);
        status.ahead_of_default = ahead_of_default;
        status.insertions = files.iter().map(|file| file.insertions).sum();
        status.deletions = files.iter().map(|file| file.deletions).sum();
        status.truncated = output.truncated || files.len() > FILE_LIMIT;
        status.files = files.iter().take(FILE_LIMIT).cloned().collect();
        status.operation = git_operation(&dirs.dir);
        options.signal.check()?;
        Ok(GitState {
            status,
            files,
            top: Some(top),
            dirs: Some(dirs),
            remote: selected.remote,
            upstream: selected.upstream,
            incomplete: output.truncated,
        })
    })
}

/// The status of a folder as the panel shows it, before GitHub is asked.
pub fn read_git(cwd: &Path) -> BoxFuture<'_, Result<GitStatus>> {
    Box::pin(async move { Ok(read_git_state(cwd, &RunOptions::default()).await?.status) })
}
