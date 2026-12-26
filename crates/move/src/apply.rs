//! Writes the files, then the branch, then the staging area. A refused merge changes nothing.

use fl_base::Result;
use fl_exec::sandbox::{NewSandbox, SandboxOwner, SandboxOwnerKind};
use fl_proto_services::moves::MovePlace;

use crate::error::failed;
use crate::folder_state::{find_repo, root_commit};
use crate::git::{QUIET_CONFIG, zero_ended};
use crate::plan::{Files, LandContext, Plan, before_snapshot};

const NO_LFS: [&str; 6] = [
    "-c",
    "filter.lfs.process=",
    "-c",
    "filter.lfs.smudge=cat",
    "-c",
    "filter.lfs.required=false",
];

pub(crate) async fn apply(ctx: &LandContext, planned: &mut Plan) -> Result<()> {
    let files = std::mem::replace(&mut planned.files, Files::None);
    let journal = &mut planned.journal;
    let Some(work) = journal.work.clone() else {
        return Ok(());
    };
    let code = ctx.code()?;
    let (folder, before) = match files {
        Files::None => return Ok(()),
        Files::Folder(folder, before) => (folder, before),
        Files::Sandbox => {
            let owner = SandboxOwner {
                kind: SandboxOwnerKind::Chat,
                label: fl_base::utf16::head(&ctx.manifest.title, 200).to_owned(),
                session_id: Some(ctx.manifest.session_id.clone()),
            };
            let mut new = NewSandbox::new(owner);
            new.base = Some(code.tip.clone());
            new.id = journal.sandbox.clone();
            new.branch = journal.branch.clone();
            new.keep_branch = true;
            new.config = QUIET_CONFIG
                .iter()
                .chain(&NO_LFS)
                .map(|part| part.to_string())
                .collect();
            let record = ctx.sandboxes.create(new).await?.record;
            let folder = find_repo(record.path.as_ref(), &ctx.abort)
                .await?
                .ok_or_else(|| failed("The separate working copy could not be opened."))?;
            journal.folder = record.path.into();
            let before = before_snapshot(&folder, ctx).await?;
            (folder, before)
        }
    };
    let merge = folder.git.with_env("GIT_INDEX_FILE", &before.index_file);
    merge
        .run(&["read-tree", "-m", "-u", &before.work, &work])
        .await?;
    // A sparse checkout writes nothing outside its patterns: what is not staged has no other home.
    let args = [
        "diff-tree",
        "-r",
        "-z",
        "--name-only",
        "--no-renames",
        "--diff-filter=d",
    ];
    let mut args = args.to_vec();
    args.extend([code.index.as_str(), work.as_str()]);
    let mut unwritten = folder.git.list(&args).await?;
    unwritten.retain(|path| !folder.top.join(path).exists());
    if !unwritten.is_empty() {
        let args = [
            "checkout-index",
            "--ignore-skip-worktree-bits",
            "-f",
            "-z",
            "--stdin",
        ];
        merge.feed(&args, Some(zero_ended(&unwritten))).await?;
    }
    // No `head` in a folder that was already there: its Git state stays as it is.
    if !folder.own || (journal.place != MovePlace::Sandbox && journal.head.is_none()) {
        return Ok(());
    }
    let tip = code.tip.as_str();
    if let Some(branch) = &journal.branch {
        let name = format!("refs/heads/{branch}");
        folder.git.run(&["update-ref", &name, tip]).await?;
        folder.git.run(&["symbolic-ref", "HEAD", &name]).await?;
    } else if tip != root_commit(&folder).await? {
        folder
            .git
            .run(&["update-ref", "--no-deref", "HEAD", tip])
            .await?;
    }
    // `-i`: files with unstaged changes are what is meant to differ from the staging area.
    folder
        .git
        .run(&["read-tree", "-m", "-i", &code.index])
        .await?;
    folder
        .git
        .try_run(&["update-index", "-q", "--refresh"])
        .await?;
    Ok(())
}
