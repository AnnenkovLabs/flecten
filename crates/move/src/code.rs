//! Code without a chat: a folder as one commit in a bundle, landed in a sandbox or applied back.

use std::fs;
use std::path::{Path, PathBuf};

use fl_base::fs::create_dir_durable;
use fl_base::{Abort, Result};
use fl_exec::sandbox::{NewSandbox, SandboxManager, SandboxOwner, SandboxOwnerKind};
use fl_proto_services::chats::Code;
use fl_proto_services::moves::{MoveErrorCode, MoveFileName};

use crate::chat::verify_bundle;
use crate::error::{failed, move_error};
use crate::folder::STATE_FOLDERS;
use crate::folder_state::{Folder, empty_tree, find_repo, head, merging};
use crate::inspect::check_submodules;
use crate::pack::{describe_file, known_commits, refs_of};
use crate::snapshot::snapshot;

pub(crate) async fn repository(path: &Path, abort: &Abort) -> Result<Folder> {
    match find_repo(path, abort).await? {
        Some(folder) => Ok(folder),
        None => Err(failed(format!(
            "{} is not a Git repository.",
            path.display()
        ))),
    }
}

#[derive(Clone, Debug)]
pub struct PackCode {
    /// Folder whose files travel, uncommitted work included.
    pub folder: PathBuf,
    /// Package folder, made here.
    pub dir: PathBuf,
    pub id: String,
    /// Commits the other side has: their history stays here.
    pub known: Vec<String>,
    /// Parent of the packed commit instead of HEAD; the other side must have it.
    pub base: Option<String>,
    pub abort: Abort,
}

/// The folder as it is now, as one commit in a bundle. Taken with a private index: nothing of the
/// user's repository changes. Ignored files stay.
pub async fn pack_code(input: &PackCode) -> Result<Code> {
    let PackCode { dir, id, abort, .. } = input;
    let folder = repository(&input.folder, abort).await?;
    if merging(&folder).await? {
        let message = "A merge, rebase or unresolved conflict is under way.";
        return Err(move_error(MoveErrorCode::Merge, message));
    }
    let _ = fs::remove_dir_all(dir);
    create_dir_durable(dir, Some(0o700))?;
    let scratch = dir.join("scratch");
    let snap = snapshot(&folder, &scratch.join("index"), &[]).await?;
    check_submodules(&folder, Some(&snap.index_file)).await?;
    // ponytail: files in Git LFS travel as their pointers when they were never pushed; refuse them as
    // a move does (lfs.rs) if chats in LFS repositories come up.
    let git = &folder.git;
    let parent = match (&input.base, head(&folder).await?) {
        (Some(base), _) => base.clone(),
        (None, Some(head)) => head,
        (None, None) => {
            let empty = empty_tree(git).await?;
            git.line(&["commit-tree", &empty, "-m", "flecten: root"])
                .await?
        }
    };
    let work = git
        .line(&[
            "commit-tree",
            &snap.work,
            "-p",
            &parent,
            "-m",
            "flecten: work",
        ])
        .await?;
    let name = format!("{}/work", refs_of(id));
    let known = match &input.base {
        Some(base) => vec![base.clone()],
        None => known_commits(&folder, &input.known).await?,
    };
    let bundle = dir.join(MoveFileName::Code.as_str());
    let bundled = async {
        git.run(&["update-ref", &name, &work]).await?;
        let excluded: Vec<String> = known.iter().map(|commit| format!("^{commit}")).collect();
        let target = bundle.to_string_lossy();
        let mut args = vec!["bundle", "create", &target, &name];
        args.extend(excluded.iter().map(String::as_str));
        git.run(&args).await
    }
    .await;
    let _ = git.try_run(&["update-ref", "-d", &name]).await;
    let _ = fs::remove_dir_all(&scratch);
    bundled?;
    let file = describe_file(dir, MoveFileName::Code, abort).await?;
    Ok(Code {
        id: id.clone(),
        file,
        work,
    })
}

/// Keeps the commit from being collected: the changes of a chat are read against it.
pub async fn keep_commit(folder: &Path, name: &str, commit: &str, abort: &Abort) -> Result<()> {
    let repo = repository(folder, abort).await?;
    let name = format!("refs/flecten/chats/{name}");
    repo.git.run(&["update-ref", &name, commit]).await?;
    Ok(())
}

/// Lets the commit of `keep_commit` be collected; a folder that is gone has nothing to drop.
pub async fn drop_commit(folder: &Path, name: &str) -> Result<()> {
    if !folder.exists() {
        return Ok(());
    }
    let abort = Abort::timeout(std::time::Duration::from_secs(30));
    if let Some(repo) = find_repo(folder, &abort).await? {
        let name = format!("refs/flecten/chats/{name}");
        repo.git.run(&["update-ref", "-d", &name]).await?;
    }
    Ok(())
}

/// Commits of the folder, newest first, for the other side to say which it has.
pub async fn commits_of(folder: &Path, abort: &Abort) -> Result<Vec<String>> {
    let repo = repository(folder, abort).await?;
    if head(&repo).await?.is_none() {
        return Ok(Vec::new());
    }
    let listed = repo
        .git
        .run(&["rev-list", "--max-count=4000", "HEAD"])
        .await?;
    Ok(listed.lines().map(str::to_owned).collect())
}

/// Checks the bundle against its description and takes its objects in, without any ref.
pub(crate) async fn unbundle(
    folder: &Folder,
    dir: &Path,
    code: &Code,
    abort: &Abort,
) -> Result<()> {
    let found = describe_file(dir, MoveFileName::Code, abort).await?;
    if found.bytes != code.file.bytes || found.sha256 != code.file.sha256 {
        return Err(failed("The code arrived damaged."));
    }
    let file = dir.join(MoveFileName::Code.as_str());
    verify_bundle(&folder.git, &file).await?;
    folder
        .git
        .run(&["bundle", "unbundle", &file.to_string_lossy()])
        .await?;
    Ok(())
}

pub struct LandCode {
    /// Project folder here.
    pub cwd: PathBuf,
    pub dir: PathBuf,
    pub code: Code,
    /// The chat that works in the sandbox.
    pub chat: String,
    pub title: String,
    pub sandboxes: SandboxManager,
    pub abort: Abort,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LandedCode {
    pub folder: String,
    pub branch: String,
}

/// A sandbox holding the code that arrived. A repeat of the same id answers the same sandbox.
pub async fn land_code(input: &LandCode) -> Result<LandedCode> {
    let LandCode {
        code,
        chat,
        sandboxes,
        abort,
        ..
    } = input;
    if let Some(known) = sandboxes.for_session(chat) {
        return Ok(LandedCode {
            folder: known.path,
            branch: known.branch,
        });
    }
    let folder = repository(&input.cwd, abort).await?;
    unbundle(&folder, &input.dir, code, abort).await?;
    // A folder made for this chat has no commit yet: it gets the last commit of the other side.
    if head(&folder).await?.is_none() {
        let parent = format!("{}^", code.work);
        folder.git.run(&["update-ref", "HEAD", &parent]).await?;
        folder.git.run(&["reset", "--hard", "--quiet"]).await?;
    }
    let owner = SandboxOwner {
        kind: SandboxOwnerKind::Chat,
        label: input.title.clone(),
        session_id: Some(chat.clone()),
    };
    let mut new = NewSandbox::new(owner);
    new.id = Some(format!("sb_{}", code.id.trim_start_matches("mv_")));
    new.base = Some(code.work.clone());
    let record = sandboxes.create(new).await?.record;
    Ok(LandedCode {
        folder: record.path,
        branch: record.branch,
    })
}

/// Empties a folder made for a chat of what landed there, so it can be removed. Anything somebody
/// committed, changed or added keeps the folder as it is.
pub async fn unland_code(cwd: &Path, work: &str, abort: &Abort) -> Result<()> {
    let Some(folder) = find_repo(cwd, abort).await? else {
        return Ok(());
    };
    let parent = format!("{work}^");
    let landed = folder
        .git
        .try_run(&["rev-parse", "--verify", "--quiet", &parent])
        .await?;
    let Some(landed) = landed else {
        return Ok(());
    };
    if head(&folder).await?.as_deref() != Some(landed.trim()) {
        return Ok(());
    }
    let own: Vec<String> = STATE_FOLDERS
        .iter()
        .map(|name| format!(":(exclude){name}"))
        .collect();
    let mut status = vec!["status", "--porcelain", "--ignored", "--", "."];
    status.extend(own.iter().map(String::as_str));
    let changed = folder.git.run(&status).await?;
    let branches = folder
        .git
        .run(&["for-each-ref", "--format=%(refname)", "refs/heads"])
        .await?;
    if !changed.is_empty() || branches.trim().contains('\n') {
        return Ok(());
    }
    folder
        .git
        .run(&["rm", "-r", "-q", "--ignore-unmatch", "--", "."])
        .await?;
    Ok(())
}
