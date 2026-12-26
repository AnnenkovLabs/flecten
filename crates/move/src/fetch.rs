//! The commits of a package in the repository that receives them.

use fl_base::Result;
use fl_exec::sandbox::list_checkouts;
use fl_proto_services::moves::MoveGit;

use crate::chat::verify_bundle;
use crate::error::failed;
use crate::folder::STATE_FOLDERS;
use crate::folder_state::{Folder, commit_of};
use crate::pack::refs_of;
use crate::plan::{LandContext, mismatch};

/// Brings the commits of the package into the repository and checks what they would write.
pub(crate) async fn fetch_code(folder: &Folder, ctx: &LandContext) -> Result<()> {
    let MoveGit {
        tip, work, index, ..
    } = ctx.code()?;
    let refs = refs_of(&ctx.manifest.id);
    let file = ctx.dir.join("code.bundle");
    let git = &folder.git;
    verify_bundle(git, &file).await?;
    let spec = format!("+{refs}/*:{refs}/*");
    git.run(&[
        "fetch",
        "--quiet",
        "--no-tags",
        &file.to_string_lossy(),
        &spec,
    ])
    .await?;
    let parents = git
        .line(&["rev-list", "--parents", "-n", "1", &format!("{refs}/work")])
        .await?;
    let staged = git
        .line(&["rev-parse", &format!("{refs}/index^{{tree}}")])
        .await?;
    if parents != format!("{work} {tip}") || &staged != index {
        return Err(mismatch());
    }
    let bad = |path: &str| failed(format!("The package would write {path}."));
    for tree in [tip, work, index] {
        for entry in git
            .list(&["ls-tree", "-r", "-z", "--full-tree", tree])
            .await?
        {
            let path = entry
                .split_once('\t')
                .map_or(entry.as_str(), |(_, path)| path);
            let unsafe_part =
                |part: &str| matches!(part.to_lowercase().as_str(), "" | "." | ".." | ".git");
            if path.split('/').any(unsafe_part) {
                return Err(bad(path));
            }
        }
    }
    // Committed state files are the project's own; uncommitted ones never travel.
    for tree in [work, index] {
        let changed = git
            .list(&["diff-tree", "-r", "-z", "--name-only", tip, tree])
            .await?;
        let state = |path: &&String| path.split('/').any(|part| STATE_FOLDERS.contains(&part));
        if let Some(path) = changed.iter().find(state) {
            return Err(bad(path));
        }
    }
    Ok(())
}

pub(crate) async fn drop_refs(folder: &Folder, move_id: &str) {
    for name in ["tip", "work", "index"] {
        let name = format!("{}/{name}", refs_of(move_id));
        let _ = folder.git.try_run(&["update-ref", "-d", &name]).await;
    }
}

pub(crate) async fn descends(folder: &Folder, from: &str, to: &str) -> Result<bool> {
    let args = ["merge-base", "--is-ancestor", from, to];
    Ok(folder.git.try_run(&args).await?.is_some())
}

/// A branch may take `tip` when nobody has it checked out and nothing on it gets lost.
pub(crate) async fn branch_free(folder: &Folder, branch: &str, tip: &str) -> Result<bool> {
    let checkouts = list_checkouts(&folder.top).await;
    if checkouts
        .iter()
        .any(|checkout| checkout.branch.as_deref() == Some(branch))
    {
        return Ok(false);
    }
    match commit_of(folder, &format!("refs/heads/{branch}")).await? {
        Some(at) => descends(folder, &at, tip).await,
        None => Ok(true),
    }
}
