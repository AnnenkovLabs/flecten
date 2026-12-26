//! A folder whose files git can read, and the state of its Git.

use std::fs;
use std::path::{Path, PathBuf};

use fl_base::paths::{canonical_path, resolve_from};
use fl_base::{Abort, Error, Result};

use crate::folder::STATE_FOLDERS;
use crate::git::{Git, RAW_ATTRIBUTES};

/// The user's repository, or a temporary one around a folder without Git.
#[derive(Clone, Debug)]
pub struct Folder {
    pub(crate) git: Git,
    pub top: PathBuf,
    pub own: bool,
}

/// The repository that holds `path`.
pub async fn find_repo(path: &Path, abort: &Abort) -> Result<Option<Folder>> {
    let Some(top) = Git::new(path, abort)
        .try_run(&["rev-parse", "--show-toplevel"])
        .await?
    else {
        return Ok(None);
    };
    let top = canonical_path(Path::new(top.trim()))?;
    Ok(Some(Folder {
        git: Git::new(&top, abort),
        top,
        own: true,
    }))
}

/// A repository kept in `scratch` whose work tree is a folder without Git.
pub(crate) async fn shadow_folder(path: &Path, scratch: &Path, abort: &Abort) -> Result<Folder> {
    let repo = scratch.join("folder");
    create(&repo)?;
    Git::new(&repo, abort).run(&["init", "--quiet"]).await?;
    let git_dir = repo.join(".git");
    let info = git_dir.join("info");
    create(&info)?;
    let exclude = format!("node_modules/\n.env*\n{}\n", STATE_FOLDERS.join("\n"));
    write(&info.join("exclude"), &exclude)?;
    // Plain files travel byte for byte, whatever line endings or filters Git is set up with here.
    write(&info.join("attributes"), RAW_ATTRIBUTES)?;
    let top = canonical_path(path)?;
    let git = Git::new(&top, abort)
        .with_env("GIT_DIR", git_dir)
        .with_env("GIT_WORK_TREE", &top);
    Ok(Folder {
        git,
        top,
        own: false,
    })
}

pub(crate) async fn open_folder(path: &Path, scratch: &Path, abort: &Abort) -> Result<Folder> {
    match find_repo(path, abort).await? {
        Some(folder) => Ok(folder),
        None => shadow_folder(path, scratch, abort).await,
    }
}

pub(crate) fn create(path: &Path) -> Result<()> {
    fs::create_dir_all(path).map_err(|error| Error::file("create", path, error))
}

pub(crate) fn write(path: &Path, text: &str) -> Result<()> {
    fs::write(path, text).map_err(|error| Error::file("write", path, error))
}

/// The commit HEAD is on; nothing for a branch without any.
pub async fn head(folder: &Folder) -> Result<Option<String>> {
    commit_of(folder, "HEAD").await
}

pub(crate) async fn commit_of(folder: &Folder, name: &str) -> Result<Option<String>> {
    let commit = format!("{name}^{{commit}}");
    let found = folder
        .git
        .try_run(&["rev-parse", "--verify", "--quiet", &commit])
        .await?;
    Ok(found.map(|text| text.trim().to_owned()))
}

/// The commit that stands for "no history": the same id in every repository.
pub(crate) async fn root_commit(folder: &Folder) -> Result<String> {
    let epoch = "@0 +0000";
    let git = folder
        .git
        .with_env("GIT_AUTHOR_DATE", epoch)
        .with_env("GIT_COMMITTER_DATE", epoch);
    let empty = empty_tree(&git).await?;
    git.line(&["commit-tree", &empty, "-m", "flecten: root"])
        .await
}

pub(crate) async fn empty_tree(git: &Git) -> Result<String> {
    Ok(git
        .feed(&["mktree"], Some(Vec::new()))
        .await?
        .trim()
        .to_owned())
}

/// Full name of the branch HEAD points at, born or not; nothing when it is detached.
pub(crate) async fn head_ref(folder: &Folder) -> Result<Option<String>> {
    let found = folder
        .git
        .try_run(&["symbolic-ref", "--quiet", "HEAD"])
        .await?;
    Ok(found.map(|text| text.trim().to_owned()))
}

pub(crate) async fn merging(folder: &Folder) -> Result<bool> {
    let marks = [
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "rebase-merge",
        "rebase-apply",
    ];
    let mut args = vec!["rev-parse"];
    args.extend(marks.iter().flat_map(|name| ["--git-path", name]));
    let paths = folder.git.run(&args).await?;
    let marked = paths
        .lines()
        .any(|path| !path.is_empty() && resolve_from(&folder.top, Path::new(path)).exists());
    Ok(marked || !folder.git.run(&["ls-files", "-u", "-z"]).await?.is_empty())
}
