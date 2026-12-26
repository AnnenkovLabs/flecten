//! Where the files of an arriving chat go. Nothing of the user changes here.

use std::fs;
use std::path::{Component, Path, PathBuf};

use fl_base::paths::canonical_path;
use fl_base::{Abort, Error, Result};
use fl_exec::sandbox::{SANDBOX_BRANCH_PREFIX, SandboxManager, new_sandbox_id};
use fl_proto_services::moves::{MoveErrorCode, MoveGit, MoveManifest, MoveMarkState, MovePlace};

use crate::error::{failed, move_error};
use crate::fetch::{branch_free, fetch_code};
use crate::folder::{STATE_FOLDERS, folder_record, new_folder};
use crate::folder_state::{
    Folder, commit_of, create, empty_tree, find_repo, head, head_ref, root_commit, write,
};
use crate::git::{Git, RAW_ATTRIBUTES};
use crate::journal::{Head, Journal};
use crate::mark::Mark;
use crate::returned::returned;
use crate::snapshot::{Snapshot, present, snapshot};

pub(crate) struct LandContext {
    pub cwd: PathBuf,
    pub profile: PathBuf,
    /// Package folder and a scratch folder inside it.
    pub dir: PathBuf,
    pub scratch: PathBuf,
    pub manifest: MoveManifest,
    pub abort: Abort,
    pub sandboxes: SandboxManager,
}

impl LandContext {
    pub(crate) fn code(&self) -> Result<&MoveGit> {
        self.manifest
            .git
            .as_ref()
            .ok_or_else(|| failed("The package has no files."))
    }
}

/// The files a land writes.
pub(crate) enum Files {
    None,
    /// In a sandbox that is made when they are written.
    Sandbox,
    Folder(Folder, Snapshot),
}

pub(crate) struct Plan {
    pub journal: Journal,
    pub files: Files,
}

fn same(left: Option<&Path>, right: &Path) -> bool {
    left.is_some_and(|left| canonical_path(left).ok() == canonical_path(right).ok())
}

pub(crate) fn mismatch() -> Error {
    failed("The package does not match its description.")
}

/// The folder as it is, plus the ignored files the package would write over.
pub(crate) async fn before_snapshot(folder: &Folder, ctx: &LandContext) -> Result<Snapshot> {
    let plain = snapshot(folder, &ctx.scratch.join("plain"), &[]).await?;
    let extras = present(folder, &plain.work, &ctx.code()?.work).await?;
    match extras.is_empty() {
        true => Ok(plain),
        false => snapshot(folder, &ctx.scratch.join("before"), &extras).await,
    }
}

/// Where the chat will work, and the project folder that keeps it.
pub(crate) struct At {
    pub folder: PathBuf,
    pub cwd: PathBuf,
    pub made: bool,
}

pub(crate) async fn journal_of(
    folder: Folder,
    ctx: &LandContext,
    place: MovePlace,
    at: At,
    branch: Option<String>,
    before: Snapshot,
) -> Result<Plan> {
    let MoveGit { tip, work, .. } = ctx.code()?;
    // A package without history moves no branch, and leaves the Git state of a folder with one.
    let rootless = *tip == root_commit(&folder).await?;
    let moved = branch.filter(|_| folder.own && !rootless);
    let branch_before = match &moved {
        Some(branch) => commit_of(&folder, &format!("refs/heads/{branch}")).await?,
        None => None,
    };
    let keeps_git = folder.own && !(rootless && head(&folder).await?.is_some());
    let head_state = match keeps_git {
        true => Some(Head {
            r#ref: head_ref(&folder).await?,
            commit: head(&folder).await?,
        }),
        false => None,
    };
    let journal = Journal {
        place,
        cwd: at.cwd,
        made: at.made,
        folder: at.folder,
        sandbox: None,
        branch: moved,
        branch_before,
        head: head_state,
        before: Some(before.work.clone()),
        work: Some(work.clone()),
        tip: Some(tip.clone()),
        index_before: keeps_git.then(|| before.index.clone()),
    };
    Ok(Plan {
        journal,
        files: Files::Folder(folder, before),
    })
}

/// A repository for the package, at a folder that holds nothing yet.
async fn init_repo(path: &Path, ctx: &LandContext) -> Result<Folder> {
    let format = if ctx.code()?.tip.len() == 64 {
        "sha256"
    } else {
        "sha1"
    };
    let format = format!("--object-format={format}");
    Git::new(path, &ctx.abort)
        .run(&["init", "--quiet", &format])
        .await?;
    find_repo(path, &ctx.abort)
        .await?
        .ok_or_else(|| failed(format!("git could not set up {}.", path.display())))
}

/// The folder made for a move is SHA-1 before anybody knows what will arrive.
async fn match_format(folder: Folder, ctx: &LandContext) -> Result<Folder> {
    let format = folder
        .git
        .line(&["rev-parse", "--show-object-format"])
        .await?;
    if (ctx.code()?.tip.len() == 64) == (format == "sha256") {
        return Ok(folder);
    }
    if !folder_record(&ctx.profile, &ctx.manifest.id)?.exists() {
        let message = format!("{} uses another Git object format.", folder.top.display());
        return Err(move_error(MoveErrorCode::Folder, &message));
    }
    let git_dir = folder.top.join(".git");
    fs::remove_dir_all(&git_dir).map_err(|error| Error::file("remove", &git_dir, error))?;
    init_repo(&folder.top, ctx).await
}

/// The project inside a repository made for this move: the same subfolder as where it was.
fn project_in(folder: &Folder, ctx: &LandContext) -> Result<PathBuf> {
    let prefix = Path::new(&ctx.code()?.prefix);
    if prefix.as_os_str().is_empty() || !folder_record(&ctx.profile, &ctx.manifest.id)?.exists() {
        return Ok(ctx.cwd.clone());
    }
    if !prefix
        .components()
        .all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
    {
        return Err(mismatch());
    }
    Ok(folder.top.join(prefix))
}

pub(crate) async fn plan(ctx: &LandContext, mark: Option<&Mark>) -> Result<Plan> {
    let cwd = ctx.cwd.as_path();
    let bound = ctx.sandboxes.for_session(&ctx.manifest.session_id);
    let bound = bound.as_ref().map(|record| Path::new(&record.path));
    let left = mark
        .filter(|mark| mark.kept.mark.state == MoveMarkState::Left)
        .and_then(|mark| mark.kept.mark.left.as_ref().map(|left| (mark, left)))
        .filter(|(_, left)| {
            let folder = Path::new(&left.folder);
            folder.exists() && (same(Some(cwd), folder) || same(bound, folder))
        });
    let Some(code) = &ctx.manifest.git else {
        let (place, at) = match left {
            Some((_, left)) => (MovePlace::Returned, PathBuf::from(&left.folder)),
            None => (MovePlace::Folder, cwd.to_owned()),
        };
        return Ok(Plan {
            journal: Journal::untouched(place, &at, cwd),
            files: Files::None,
        });
    };
    if let Some((mark, left)) = left
        && let Some(found) = returned(ctx, mark, left).await?
    {
        return Ok(found);
    }
    let mut target = find_repo(cwd, &ctx.abort).await?;
    if let Some(target) = &target
        && head(target).await?.is_some()
    {
        fetch_code(target, ctx).await?;
        let sandbox = new_sandbox_id();
        let free = match &code.branch {
            Some(branch) if branch_free(target, branch, &code.tip).await? => Some(branch.clone()),
            _ => None,
        };
        let name = free.unwrap_or_else(|| format!("{SANDBOX_BRANCH_PREFIX}{sandbox}"));
        let mut journal = Journal::untouched(MovePlace::Sandbox, cwd, cwd);
        journal.branch_before = commit_of(target, &format!("refs/heads/{name}")).await?;
        journal.sandbox = Some(sandbox);
        journal.branch = Some(name);
        journal.tip = Some(code.tip.clone());
        journal.work = Some(code.work.clone());
        return Ok(Plan {
            journal,
            files: Files::Sandbox,
        });
    }
    // A folder without Git that changed meanwhile stays as it is: the chat gets one next to it.
    let made = left.is_some();
    let ours = made || target.is_none() || folder_record(&ctx.profile, &ctx.manifest.id)?.exists();
    let mut home = cwd.to_owned();
    let target = if made {
        home = new_folder(cwd)?;
        init_repo(&home, ctx).await?
    } else {
        create(cwd)?;
        let entries = fs::read_dir(cwd).map_err(|error| Error::file("read", cwd, error))?;
        let mut empty = true;
        for entry in entries {
            let name = entry?.file_name();
            empty &= STATE_FOLDERS.iter().any(|state| name == *state);
        }
        if target.is_none() && !empty {
            let message = format!(
                "{} is not empty and has no Git history to add to.",
                cwd.display()
            );
            return Err(move_error(MoveErrorCode::Folder, &message));
        }
        let target = match target.take() {
            Some(target) => match_format(target, ctx).await?,
            None => init_repo(cwd, ctx).await?,
        };
        if same(Some(cwd), &target.top) {
            home = project_in(&target, ctx)?;
        }
        target
    };
    // Files of a folder without Git stay byte for byte also in the repository made for them.
    if ours && code.tip == root_commit(&target).await? {
        let info = target.top.join(".git/info");
        create(&info)?;
        write(&info.join("attributes"), RAW_ATTRIBUTES)?;
    }
    fetch_code(&target, ctx).await?;
    let before = snapshot(&target, &ctx.scratch.join("before"), &[]).await?;
    if before.work != empty_tree(&target.git).await? {
        let message = format!(
            "{} is not empty and has no commit to start from.",
            target.top.display()
        );
        return Err(move_error(MoveErrorCode::Folder, &message));
    }
    let at = At {
        folder: home.clone(),
        cwd: home,
        made,
    };
    journal_of(
        target,
        ctx,
        MovePlace::Folder,
        at,
        code.branch.clone(),
        before,
    )
    .await
}
