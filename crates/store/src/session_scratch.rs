//! The files an agent made for itself follow its deleted chat.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use fl_base::fs::rename_with_retry;
use fl_base::paths::scratch_root;
use fl_base::{Error, Result};

/// Moves the scratch folders of a chat and its Worker into `trash`, where they expire with it.
pub(crate) fn archive_session_scratch(cwd: &Path, id: &str, trash: &Path) -> Result<()> {
    let root = scratch_root(cwd);
    if !is_own_folder(&root)? {
        return Ok(());
    }
    for (owner, name) in [(id, "scratch"), (&format!("{id}_worker"), "worker-scratch")] {
        let folder = root.join(owner);
        if is_own_folder(&folder)? {
            rename_with_retry(&folder, &trash.join(name))?;
        }
    }
    Ok(())
}

/// A link is not followed: what it points to belongs to someone else.
fn is_own_folder(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(info) => Ok(info.is_dir()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(Error::file("read", path, error)),
    }
}
