//! Folders of this computer, for a computer that chooses a project here.

use std::path::{Path, PathBuf};

use fl_base::paths::{home_dir, resolve};
use fl_base::strings::locale_compare;
use fl_base::{BoxFuture, Error, Result};
use fl_daemon_core::{ProblemCode, refuse};
use fl_proto_services::computers::{ComputerFolder, ComputerFolders};

const MOST: usize = 500;

fn invalid() -> Error {
    refuse(
        422,
        ProblemCode::InvalidWorkspace,
        "Cannot read the folder.",
    )
}

fn read(path: &Path) -> Result<ComputerFolders> {
    if !path.is_absolute() {
        return Err(invalid());
    }
    let directory = resolve(path);
    let mut entries: Vec<(String, std::fs::FileType)> = std::fs::read_dir(&directory)
        .map_err(|_| invalid())?
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let name = entry.file_name().into_string().ok()?;
            Some((name, entry.file_type().ok()?))
        })
        .filter(|(name, kind)| !name.starts_with('.') && (kind.is_dir() || kind.is_symlink()))
        .collect();
    entries.sort_by(|left, right| locale_compare(&left.0, &right.0));
    let text = |path: &Path| path.to_string_lossy().into_owned();
    let mut folders = Vec::new();
    for (name, kind) in entries {
        let child = directory.join(&name);
        if kind.is_symlink() && !child.is_dir() {
            continue;
        }
        let repository = child.join(".git").exists();
        folders.push(ComputerFolder {
            name,
            path: text(&child),
            repository,
        });
        if folders.len() == MOST {
            break;
        }
    }
    Ok(ComputerFolders {
        path: text(&directory),
        parent: directory.parent().map(text),
        folders,
    })
}

/// The folders inside `path`, the home folder without one.
pub fn folders(path: Option<PathBuf>) -> BoxFuture<'static, Result<ComputerFolders>> {
    let path = path.unwrap_or_else(home_dir);
    fl_base::task::blocking("folders", Box::new(move || read(&path)))
}
