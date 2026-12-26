//! Git LFS keeps file contents beside the repository; a move carries only what a remote also has.

use std::collections::{HashMap, HashSet};

use fl_base::Result;
use fl_proto_services::moves::MoveErrorCode;

use crate::error::move_error;
use crate::folder_state::Folder;
use crate::git::zero_ended;

/// Changed LFS files whose content no remote holds would arrive as empty pointers.
pub(crate) async fn check_lfs(folder: &Folder, base: Option<&str>, work: &str) -> Result<()> {
    let git = &folder.git;
    if git
        .try_run(&["config", "--get", "filter.lfs.clean"])
        .await?
        .is_none()
    {
        return Ok(());
    }
    let changed = match base {
        Some(base) => {
            git.list(&["diff", "--name-only", "-z", "--diff-filter=d", base, work])
                .await?
        }
        None => {
            git.list(&["ls-tree", "-r", "-z", "--name-only", "--full-tree", work])
                .await?
        }
    };
    if changed.is_empty() {
        return Ok(());
    }
    let args = ["check-attr", "-z", "--stdin", "filter"];
    let attributes = git.feed(&args, Some(zero_ended(&changed))).await?;
    let fields: Vec<&str> = attributes.split('\0').collect();
    let lfs: HashSet<&str> = fields
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|entry| entry[2] == "lfs")
        .map(|entry| entry[0])
        .collect();
    if lfs.is_empty() {
        return Ok(());
    }
    let mut blobs = HashMap::new();
    for entry in git
        .list(&["ls-tree", "-r", "-z", "--full-tree", work])
        .await?
    {
        let Some((info, path)) = entry.split_once('\t') else {
            continue;
        };
        if let Some(blob) = info.split(' ').nth(2).filter(|_| lfs.contains(path)) {
            blobs.insert(blob.to_owned(), path.to_owned());
        }
    }
    let mut unpushed: HashSet<&str> = blobs.keys().map(String::as_str).collect();
    // Every object of every remote-tracking branch, too many to keep: read as it comes.
    let args = [
        "rev-list",
        "--objects",
        "--no-object-names",
        "--missing=allow-promisor",
        "--remotes",
    ];
    git.scan(&args, &mut |id| {
        unpushed.remove(id);
        unpushed.is_empty()
    })
    .await?;
    match unpushed.iter().next().and_then(|id| blobs.get(*id)) {
        Some(path) => {
            let message = format!("{path} is in Git LFS and only on this computer.");
            Err(move_error(MoveErrorCode::Lfs, &message))
        }
        None => Ok(()),
    }
}
