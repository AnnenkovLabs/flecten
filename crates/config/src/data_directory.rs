//! The project's data folder: `.flecten`, with the former `.liquid` name still resolving to it.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;

use fl_base::paths::{canonical_path, resolve, same_project_path};
use fl_base::{Error, Result};

fn present(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(Error::file("read", path, error)),
    }
}

fn state_dir_override() -> bool {
    fl_base::env::text("FLECTEN_STATE_DIR").is_some()
}

/// False for a folder nothing was ever kept in; only opening it may create its data.
pub fn has_data_directory(root: &Path) -> Result<bool> {
    if state_dir_override() {
        return Ok(true);
    }
    let root = resolve(root);
    Ok(present(&root.join(".flecten"))? || present(&root.join(".liquid"))?)
}

/// Makes the former name of the data folder resolve to the current one.
#[cfg(unix)]
pub fn link_data_directory(_current: &Path, legacy: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(".flecten", legacy)
}

/// Makes the former name of the data folder resolve to the current one. A junction needs no
/// privilege, unlike a symbolic link.
#[cfg(windows)]
pub fn link_data_directory(current: &Path, legacy: &Path) -> io::Result<()> {
    use std::os::windows::process::CommandExt;
    let (legacy_text, current_text) = (legacy.display(), current.display());
    let status = std::process::Command::new("cmd")
        .raw_arg(format!(
            "/D /C mklink /J \"{legacy_text}\" \"{current_text}\""
        ))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(0x0800_0000)
        .status()?;
    if status.success() {
        Ok(())
    } else if legacy.symlink_metadata().is_ok() {
        Err(ErrorKind::AlreadyExists.into())
    } else {
        Err(ErrorKind::Unsupported.into())
    }
}

fn same(left: &Path, right: &Path) -> Result<bool> {
    Ok(same_project_path(
        &canonical_path(left)?,
        &canonical_path(right)?,
    ))
}

/// Moves existing data to `.flecten` whole; old journal and module paths keep resolving.
pub fn migrate_data_directory(root: &Path) -> Result<()> {
    if state_dir_override() {
        return Ok(());
    }
    let root = resolve(root);
    let (legacy, current) = (root.join(".liquid"), root.join(".flecten"));
    if !present(&legacy)? {
        let made =
            fs::create_dir_all(&current).and_then(|()| link_data_directory(&current, &legacy));
        let Err(error) = made else { return Ok(()) };
        return match error.kind() {
            // A read-only start keeps working.
            // shortcut: the old name needs symlinks; add discovery if a filesystem lacks them.
            ErrorKind::PermissionDenied
            | ErrorKind::ReadOnlyFilesystem
            | ErrorKind::Unsupported => Ok(()),
            ErrorKind::AlreadyExists if present(&legacy)? && same(&legacy, &current)? => Ok(()),
            _ => Err(Error::file("create", &legacy, error)),
        };
    }
    if present(&current)? {
        if same(&legacy, &current)? {
            return Ok(());
        }
        return Err(Error::invalid(format!(
            "Both {} and {} contain data. Resolve the storage conflict before opening this project.",
            current.display(),
            legacy.display()
        )));
    }
    let metadata = fs::symlink_metadata(&legacy).map_err(|e| Error::file("read", &legacy, e))?;
    if !metadata.is_dir() {
        return Err(Error::invalid(format!(
            "Cannot migrate {}: expected a regular data directory.",
            legacy.display()
        )));
    }
    fs::rename(&legacy, &current).map_err(|e| Error::file("move", &legacy, e))?;
    link_data_directory(&current, &legacy).map_err(|error| {
        // Without the link old paths would break, so the data goes back.
        let _ = fs::rename(&current, &legacy);
        Error::file("link", &legacy, error)
    })
}
