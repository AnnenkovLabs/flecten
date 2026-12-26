//! The git folders, the current branch and the remote it works with.

use std::path::{Path, PathBuf};

use fl_base::{BoxFuture, Result, paths};

use super::exec::chomp;
use super::{Binary, RunOptions, must_git, run};

/// The git folder of a work tree and the one all work trees share.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitDirs {
    pub dir: PathBuf,
    pub common: PathBuf,
}

pub fn git_dirs<'a>(cwd: &'a Path, options: &'a RunOptions) -> BoxFuture<'a, Option<GitDirs>> {
    Box::pin(async move {
        let args = [
            "rev-parse",
            "--path-format=absolute",
            "--git-dir",
            "--git-common-dir",
        ];
        let result = run(Binary::Git, cwd, &args, options).await;
        let (dir, common) = chomp(&result.stdout).split_once('\n')?;
        let common = paths::canonical_existing_path(Path::new(common)).ok()?;
        result.ok.then(|| GitDirs {
            dir: dir.into(),
            common,
        })
    })
}

/// The branch a branch follows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Upstream {
    /// A remote, or `.` for a local branch.
    pub remote: String,
    /// The full ref on that remote.
    pub merge: String,
}

/// The remote a branch works with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectedRemote {
    /// That of the upstream, else `origin`, else the only one.
    pub remote: Option<String>,
    pub has_remote: bool,
    pub upstream: Option<Upstream>,
}

pub fn selected_remote<'a>(
    cwd: &'a Path,
    branch: Option<&'a str>,
    options: &'a RunOptions,
) -> BoxFuture<'a, Result<SelectedRemote>> {
    Box::pin(async move {
        let tracking = async {
            let Some(branch) = branch else {
                return Ok(String::new());
            };
            let reference = format!("refs/heads/{branch}");
            let format = "--format=%(upstream:remotename)%00%(upstream:remoteref)";
            must_git(cwd, &["for-each-ref", format, "--", &reference], options).await
        };
        let (names, tracking) = tokio::try_join!(must_git(cwd, &["remote"], options), tracking)?;
        let remotes: Vec<&str> = names.lines().filter(|name| !name.is_empty()).collect();
        let (name, merge) = tracking.trim_end().split_once('\0').unwrap_or_default();
        let upstream = (!name.is_empty() && !merge.is_empty()).then(|| Upstream {
            remote: name.to_owned(),
            merge: merge.to_owned(),
        });
        let remote = if remotes.contains(&name) {
            Some(name)
        } else if remotes.contains(&"origin") {
            Some("origin")
        } else {
            remotes.first().copied().filter(|_| remotes.len() == 1)
        };
        Ok(SelectedRemote {
            remote: remote.map(str::to_owned),
            has_remote: !remotes.is_empty(),
            upstream,
        })
    })
}

/// Nothing on a detached HEAD and outside a repository.
pub fn current_branch<'a>(cwd: &'a Path, options: &'a RunOptions) -> BoxFuture<'a, Option<String>> {
    Box::pin(async move {
        let args = ["symbolic-ref", "--quiet", "HEAD"];
        let result = run(Binary::Git, cwd, &args, options).await;
        let name = result.stdout.trim_end().strip_prefix("refs/heads/")?;
        result.ok.then(|| name.to_owned())
    })
}
