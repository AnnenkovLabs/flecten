//! Listing and switching branches.

use std::collections::HashMap;
use std::path::Path;

use fl_base::git::repository_turn;
use fl_base::{Abort, BoxFuture, Error, Result, paths};
use fl_proto_services::git::GitBranch;

use super::exec::chomp;
use super::push::KEEP_IGNORED;
use super::{RunOptions, current_branch, default_branch, git_dirs, must_git, selected_remote};

const BRANCH_LIMIT: usize = 200;

struct BranchRef {
    name: String,
    reference: String,
    remote: Option<String>,
    updated_at: String,
}

async fn branch_refs(cwd: &Path, options: &RunOptions) -> Result<Vec<BranchRef>> {
    let args = [
        "for-each-ref",
        "--sort=-committerdate",
        "--format=%(refname)%00%(symref)%00%(committerdate:iso-strict)",
        "refs/heads",
        "refs/remotes",
    ];
    let output = must_git(cwd, &args, options).await?;
    let parse = |line: &str| {
        let mut fields = line.split('\0');
        let (reference, symref, updated) = (fields.next()?, fields.next()?, fields.next()?);
        if !symref.is_empty() {
            return None;
        }
        let (remote, name) = match reference.strip_prefix("refs/heads/") {
            Some(name) => (None, name),
            None => {
                let (remote, name) = reference.strip_prefix("refs/remotes/")?.split_once('/')?;
                (Some(remote.to_owned()), name)
            }
        };
        Some(BranchRef {
            name: name.to_owned(),
            reference: reference.to_owned(),
            remote,
            updated_at: updated.to_owned(),
        })
    };
    Ok(output.split('\n').filter_map(parse).collect())
}

/// One ref per branch name: the local one, else that of the preferred remote, else the newest.
fn visible(refs: Vec<BranchRef>, preferred: Option<&str>) -> Vec<BranchRef> {
    let mut selected: HashMap<&str, usize> = HashMap::new();
    for (index, reference) in refs.iter().enumerate() {
        let chosen = selected.entry(&reference.name).or_insert(index);
        let better = reference.remote.is_none() || reference.remote.as_deref() == preferred;
        if refs[*chosen].remote.is_some() && better {
            *chosen = index;
        }
    }
    let mut kept: Vec<usize> = selected.into_values().collect();
    kept.sort_unstable();
    let mut kept = kept.into_iter().peekable();
    refs.into_iter()
        .enumerate()
        .filter_map(|(index, reference)| kept.next_if_eq(&index).map(|_| reference))
        .collect()
}

pub fn list_branches(cwd: &Path) -> BoxFuture<'_, Result<Vec<GitBranch>>> {
    Box::pin(async move {
        let options = RunOptions::default();
        let Some(dirs) = git_dirs(cwd, &options).await else {
            return Ok(Vec::new());
        };
        let (refs, output, top) = tokio::try_join!(
            branch_refs(cwd, &options),
            must_git(cwd, &["worktree", "list", "--porcelain", "-z"], &options),
            must_git(cwd, &["rev-parse", "--show-toplevel"], &options),
        )?;
        let current = current_branch(cwd, &options).await;
        let remote = selected_remote(cwd, current.as_deref(), &options)
            .await?
            .remote;
        let base = default_branch(cwd, &dirs.common, remote.as_deref(), &options.signal).await?;
        let here = paths::resolve(Path::new(chomp(&top)));
        let mut worktrees = HashMap::new();
        let mut path = None;
        for field in output.split('\0') {
            if let Some(folder) = field.strip_prefix("worktree ") {
                path = Some(folder);
            }
            if let (Some(folder), Some(branch)) = (path, field.strip_prefix("branch "))
                && paths::resolve(Path::new(folder)) != here
            {
                worktrees.insert(branch, folder);
            }
        }
        let branches = visible(refs, remote.as_deref())
            .into_iter()
            .take(BRANCH_LIMIT);
        Ok(branches
            .map(|branch| GitBranch {
                current: branch.remote.is_none() && current.as_ref() == Some(&branch.name),
                default: base.as_ref() == Some(&branch.name),
                remote: branch.remote.is_some(),
                worktree: worktrees
                    .get(branch.reference.as_str())
                    .map(|path| (*path).to_owned()),
                updated_at: branch.updated_at,
                name: branch.name,
            })
            .collect())
    })
}

/// Switches to a branch, or creates it. `before_switch` runs once no other writer is at work.
pub fn switch_branch<'a>(
    cwd: &'a Path,
    name: &'a str,
    create: bool,
    before_switch: Option<BoxFuture<'a, Result<()>>>,
) -> BoxFuture<'a, Result<()>> {
    Box::pin(async move {
        if name.starts_with('-') {
            return Err(Error::invalid("A branch name cannot start with a hyphen."));
        }
        let options = RunOptions::default();
        let Some(dirs) = git_dirs(cwd, &options).await else {
            return Err(Error::invalid("This folder is not a git repository."));
        };
        let _turn = repository_turn(&dirs.common, &Abort::new()).await?;
        if let Some(before) = before_switch {
            before.await?;
        }
        let checked = must_git(cwd, &["check-ref-format", "--branch", name], &options).await?;
        let branch = checked.trim_end();
        if create {
            must_git(cwd, &["switch", "-c", branch], &options).await?;
            return Ok(());
        }
        let current = current_branch(cwd, &options).await;
        let remote = selected_remote(cwd, current.as_deref(), &options)
            .await?
            .remote;
        let refs = visible(branch_refs(cwd, &options).await?, remote.as_deref());
        let tracked = refs
            .iter()
            .find(|reference| reference.name == branch)
            .and_then(|reference| reference.remote.as_ref());
        match tracked {
            Some(remote) => {
                let full = format!("{remote}/{branch}");
                must_git(
                    cwd,
                    &["switch", KEEP_IGNORED, "--track", "--", &full],
                    &options,
                )
                .await?
            }
            None => {
                must_git(
                    cwd,
                    &["switch", KEEP_IGNORED, "--no-guess", "--", branch],
                    &options,
                )
                .await?
            }
        };
        Ok(())
    })
}
