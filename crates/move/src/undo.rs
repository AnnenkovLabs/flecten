//! Takes back a land that did not reach the chat: cut off by a crash or refused on the way.

use std::collections::HashSet;
use std::fs;

use fl_base::{Error, Result};
use fl_exec::sandbox::{Repo, Worktree, list_checkouts, remove_worktree};
use fl_proto_services::moves::MovePlace;

use crate::folder::bare;
use crate::folder_state::{Folder, commit_of, find_repo, open_folder};
use crate::journal::Journal;
use crate::plan::LandContext;
use crate::snapshot::{present, snapshot};

async fn restore_branch(folder: &Folder, journal: &Journal) -> Result<()> {
    let (Some(branch), Some(tip)) = (&journal.branch, &journal.tip) else {
        return Ok(());
    };
    let name = format!("refs/heads/{branch}");
    // Somebody else moved it since: it is no longer ours to put back.
    if commit_of(folder, &name).await?.as_ref() != Some(tip) {
        return Ok(());
    }
    match &journal.branch_before {
        Some(before) => folder.git.run(&["update-ref", &name, before, tip]).await?,
        None => folder.git.run(&["update-ref", "-d", &name, tip]).await?,
    };
    Ok(())
}

async fn undo_sandbox(ctx: &LandContext, journal: &Journal) -> Result<()> {
    let repo = find_repo(&ctx.cwd, &ctx.abort).await?;
    let (Some(repo), Some(sandbox)) = (repo, &journal.sandbox) else {
        return Ok(());
    };
    let records = ctx.sandboxes.list().await;
    if records.iter().any(|view| &view.record.id == sandbox) {
        ctx.sandboxes.remove(sandbox, true).await?;
    } else {
        // The crash came between the checkout and its record.
        for checkout in list_checkouts(&repo.top).await {
            if !checkout.path.to_string_lossy().ends_with(sandbox.as_str()) {
                continue;
            }
            let args = ["rev-parse", "--path-format=absolute", "--git-common-dir"];
            let common_dir = repo.git.line(&args).await?.into();
            let tree = Worktree {
                path: checkout.path,
                branch: journal.branch.clone().unwrap_or_default(),
                base: String::new(),
            };
            let located = Repo {
                top: repo.top.clone(),
                common_dir,
            };
            remove_worktree(&located, &tree, true).await?;
        }
    }
    restore_branch(&repo, journal).await
}

pub(crate) async fn undo(ctx: &LandContext, journal: &Journal) -> Result<()> {
    if journal.place == MovePlace::Sandbox {
        return undo_sandbox(ctx, journal).await;
    }
    let (Some(work), Some(before)) = (&journal.work, &journal.before) else {
        return Ok(());
    };
    if !journal.folder.exists() {
        return Ok(());
    }
    let folder = open_folder(&journal.folder, &ctx.scratch, &ctx.abort).await?;
    let git = &folder.git;
    let known = git
        .try_run(&["cat-file", "-e", &format!("{work}^{{tree}}")])
        .await?;
    let kept = git
        .try_run(&["cat-file", "-e", &format!("{before}^{{tree}}")])
        .await?;
    if known.is_some() && kept.is_some() {
        let plain = snapshot(&folder, &ctx.scratch.join("plain"), &[]).await?;
        let extras = present(&folder, &plain.work, work).await?;
        let current = snapshot(&folder, &ctx.scratch.join("undo"), &extras).await?;
        let changed = async |from: &str, to: &str| {
            git.list(&["diff-tree", "-r", "-z", "--name-only", from, to])
                .await
        };
        let written: HashSet<String> = changed(before, &current.work).await?.into_iter().collect();
        // Every path holds either what was there or what was coming; otherwise a person was here.
        let coming = changed(&current.work, work).await?;
        if !coming.iter().any(|path| written.contains(path)) {
            let merge = git.with_env("GIT_INDEX_FILE", &current.index_file);
            merge
                .run(&["read-tree", "-m", "-u", &current.work, before])
                .await?;
        }
    }
    if journal.made && bare(&journal.folder)? {
        return fs::remove_dir_all(&journal.folder)
            .map_err(|error| Error::file("remove", &journal.folder, error));
    }
    let Some(head) = journal.head.as_ref().filter(|_| folder.own) else {
        return Ok(());
    };
    restore_branch(&folder, journal).await?;
    if let Some(name) = &head.r#ref {
        git.run(&["symbolic-ref", "HEAD", name]).await?;
    } else if let Some(commit) = &head.commit {
        git.run(&["update-ref", "--no-deref", "HEAD", commit])
            .await?;
    }
    if let Some(index) = &journal.index_before {
        git.run(&["read-tree", "-m", "-i", index]).await?;
    }
    git.try_run(&["update-index", "-q", "--refresh"]).await?;
    Ok(())
}
