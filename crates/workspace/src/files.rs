//! Creating, renaming and deleting in the file explorer. Nothing is overwritten, and deleted
//! entries go to a trash folder of the project.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use fl_base::{BoxFuture, Error, Result, codes, hash, paths};
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "lowercase")]
enum Operation {
    Create { path: String, directory: bool },
    Rename { path: String, destination: String },
    Trash { path: String, confirm: bool },
}

static CHANGES: Mutex<()> = Mutex::new(());

fn is_protected(root: &Path, target: &Path) -> bool {
    let relative = paths::relative_posix(root, target).unwrap_or_default();
    let top = relative.split('/').next().unwrap_or_default();
    crate::INTERNAL_FOLDERS.contains(&crate::comparable_name(top).as_ref())
}

/// The path with the links of its folder resolved, when it may be changed.
fn checked(root: &Path, path: &str) -> Result<PathBuf> {
    crate::check_path(path)?;
    let target = paths::resolve_from(root, Path::new(path));
    if !target.starts_with(root) || target == root || is_protected(root, &target) {
        return Err(Error::invalid(
            "Choose a path inside the project, outside .git and .flecten.",
        ));
    }
    let (Some(parent), Some(name)) = (target.parent(), target.file_name()) else {
        return Err(Error::invalid("Invalid file path"));
    };
    let parent =
        fl_base::paths::real_path(parent).map_err(|error| Error::file("resolve", parent, error))?;
    if !parent.starts_with(root) {
        return Err(Error::invalid("Target folder is outside the project."));
    }
    let real = parent.join(name);
    if is_protected(root, &real) {
        return Err(Error::invalid(
            "Protected internal folders cannot be modified here.",
        ));
    }
    Ok(real)
}

fn taken() -> Error {
    Error::new(
        codes::ALREADY_EXISTS,
        "A file or folder with that name already exists.",
    )
}

fn absent(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(_) => Err(taken()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(Error::file("read", path, error)),
    }
}

/// Whether `destination` is `target` itself in another case, on a disk that ignores the case.
fn is_same_entry(target: &Path, destination: &Path) -> bool {
    let is_link = |path: &Path| fs::symlink_metadata(path).is_ok_and(|info| info.is_symlink());
    !is_link(destination)
        && fl_base::paths::real_path(target).is_ok_and(|real| {
            fl_base::paths::real_path(destination).is_ok_and(|other| other == real)
        })
}

fn apply(cwd: &Path, operation: Operation) -> Result<()> {
    let _turn = CHANGES.lock().unwrap_or_else(PoisonError::into_inner);
    let root = paths::canonical_existing_path(cwd)?;
    let failed = |action: &'static str, path: &Path| {
        let path = path.to_owned();
        move |error| Error::file(action, &path, error)
    };
    let (path, destination) = match &operation {
        Operation::Create { path, directory } => {
            let target = checked(&root, path)?;
            let made = if *directory {
                fs::create_dir(&target)
            } else {
                fs::File::create_new(&target).map(drop)
            };
            return made.map_err(|error| match error.kind() {
                ErrorKind::AlreadyExists => taken(),
                _ => Error::file("create", &target, error),
            });
        }
        Operation::Rename { path, destination } => (path, Some(destination)),
        Operation::Trash { path, confirm } => {
            if !confirm {
                return Err(Error::invalid("Confirm before moving to the trash."));
            }
            (path, None)
        }
    };
    let target = checked(&root, path)?;
    let info = fs::symlink_metadata(&target).map_err(failed("read", &target))?;
    if !info.is_file() && !info.is_dir() {
        return Err(Error::invalid(
            "Symlinks cannot be modified from the explorer.",
        ));
    }
    if let Some(destination) = destination {
        let destination = checked(&root, destination)?;
        if !is_same_entry(&target, &destination) {
            absent(&destination)?;
        }
        // ponytail: changes made here wait for each other; a rename that never replaces is needed
        // against other programs.
        return fs::rename(&target, &destination).map_err(failed("rename", &target));
    }
    let trash = root.join(".flecten/ide-trash");
    let mut folders = fs::DirBuilder::new();
    folders.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut folders, 0o700);
    folders.create(&trash).map_err(failed("create", &trash))?;
    if !fl_base::paths::real_path(&trash)
        .map_err(failed("resolve", &trash))?
        .starts_with(&root)
    {
        return Err(Error::invalid("Trash path resolves outside the project."));
    }
    // Deleted files must not ride into a commit, whether or not the project ignores `.flecten`.
    let ignore = trash.join(".gitignore");
    if !ignore.exists() {
        fs::write(&ignore, "*\n").map_err(failed("create", &ignore))?;
    }
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    let kept = trash.join(format!("{}-{name}", hash::uuid()));
    fs::rename(&target, kept).map_err(failed("move", &target))
}

/// Runs `{operation: "create" | "rename" | "trash", path, ..}`.
pub fn change_workspace_file(cwd: PathBuf, input: Value) -> BoxFuture<'static, Result<()>> {
    crate::on_disk(move || apply(&cwd, crate::command(input, "file change")?))
}
