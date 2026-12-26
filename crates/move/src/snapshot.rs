//! The files of a folder as trees, taken with a private index: nothing of the user's repository
//! changes.

use std::fs::{self, File, FileTimes};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use fl_base::paths::{canonical_path, relative_posix, resolve_from};
use fl_base::{Error, Result};
use fl_exec::sandbox::list_checkouts;

use crate::folder::STATE_FOLDERS;
use crate::folder_state::{Folder, create};
use crate::git::{Git, zero_ended};

#[derive(Clone, Debug)]
pub(crate) struct Snapshot {
    /// Tree of the working tree, new files included.
    pub work: String,
    /// Tree of the staging area as the user has it.
    pub index: String,
    /// Private index that matches `work`, stat data included.
    pub index_file: PathBuf,
}

fn set_times(file: &Path, accessed: SystemTime, modified: SystemTime) -> Result<()> {
    let times = FileTimes::new()
        .set_accessed(accessed)
        .set_modified(modified);
    File::options()
        .write(true)
        .open(file)
        .and_then(|open| open.set_times(times))
        .map_err(|error| Error::file("date", file, error))
}

async fn private_index(folder: &Folder, file: &Path) -> Result<Git> {
    if let Some(parent) = file.parent() {
        create(parent)?;
    }
    let _ = fs::remove_file(file);
    // A git that was killed leaves its lock, which would refuse every later attempt.
    let mut lock = file.as_os_str().to_owned();
    lock.push(".lock");
    let _ = fs::remove_file(lock);
    if folder.own {
        let source = folder
            .git
            .line(&["rev-parse", "--git-path", "index"])
            .await?;
        let source = resolve_from(&folder.top, Path::new(&source));
        if let Ok(info) = fs::metadata(&source) {
            fs::copy(&source, file).map_err(|error| Error::file("copy", &source, error))?;
            // git trusts no entry written in the same instant as its index: keep that instant.
            set_times(file, info.accessed()?, info.modified()?)?;
        }
    }
    Ok(folder.git.with_env("GIT_INDEX_FILE", file))
}

/// Changes that `git add` would not see: assume-unchanged and skip-worktree files on disk.
async fn clear_flags(folder: &Folder, git: &Git) -> Result<()> {
    let (mut assumed, mut skipped) = (Vec::new(), Vec::new());
    for entry in git.list(&["ls-files", "-v", "-z"]).await? {
        let (Some(tag), Some(path)) = (entry.chars().next(), entry.get(2..)) else {
            continue;
        };
        let assume = tag.is_ascii_lowercase();
        let skip = tag.eq_ignore_ascii_case(&'s');
        if !(assume || skip) || !folder.top.join(path).exists() {
            continue;
        }
        if assume {
            assumed.push(path.to_owned());
        }
        if skip {
            skipped.push(path.to_owned());
        }
    }
    for (flag, paths) in [
        ("--no-assume-unchanged", assumed),
        ("--no-skip-worktree", skipped),
    ] {
        if !paths.is_empty() {
            let args = ["update-index", flag, "-z", "--stdin"];
            git.feed(&args, Some(zero_ended(&paths))).await?;
        }
    }
    Ok(())
}

/// The folder as it is. `extras` are ignored files that are taken along.
pub(crate) async fn snapshot(
    folder: &Folder,
    index_file: &Path,
    extras: &[String],
) -> Result<Snapshot> {
    let git = private_index(folder, index_file).await?;
    let index = git.line(&["write-tree"]).await?;
    clear_flags(folder, &git).await?;
    let mut nested = Vec::new();
    if folder.own {
        for checkout in list_checkouts(&folder.top).await {
            let inside = relative_posix(&folder.top, &canonical_path(&checkout.path)?);
            if let Some(inside) = inside.filter(|inside| !inside.is_empty()) {
                nested.push(format!(":(top,exclude,literal){inside}"));
            }
        }
    }
    let state: Vec<String> = STATE_FOLDERS
        .iter()
        .flat_map(|name| {
            [
                format!(":(top,exclude,glob)**/{name}"),
                format!(":(top,exclude,glob)**/{name}/**"),
            ]
        })
        .collect();
    let mut add = vec!["-c", "core.sparseCheckout=false", "add", "-A", "--", ":/"];
    add.extend(state.iter().chain(&nested).map(String::as_str));
    git.run(&add).await?;
    if !extras.is_empty() {
        let args = ["add", "-f", "--pathspec-from-file=-", "--pathspec-file-nul"];
        git.with_env("GIT_LITERAL_PATHSPECS", "1")
            .feed(&args, Some(zero_ended(extras)))
            .await?;
    }
    let work = git.line(&["write-tree"]).await?;
    // `read-tree -m -u` takes entries written in the same second for changed ones. An index that
    // claims to be newer keeps the refresh from marking them again.
    let later = SystemTime::now() + Duration::from_secs(2);
    set_times(index_file, later, later)?;
    git.run(&["update-index", "-q", "--refresh"]).await?;
    Ok(Snapshot {
        work,
        index,
        index_file: index_file.to_owned(),
    })
}

/// Paths `tree` has that `from` lacks and that are on disk here: ignored files in the way.
pub(crate) async fn present(folder: &Folder, from: &str, tree: &str) -> Result<Vec<String>> {
    let args = [
        "diff-tree",
        "-r",
        "-z",
        "--name-only",
        "--no-renames",
        "--diff-filter=A",
        from,
        tree,
    ];
    let mut added = folder.git.list(&args).await?;
    added.retain(|path| folder.top.join(path).exists());
    Ok(added)
}
