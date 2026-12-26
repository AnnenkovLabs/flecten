//! Durable files of a migration: links are never followed and everything stays private to the user.

use std::fs::{self, Metadata};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

use fl_base::fs::{
    create_dir_durable, open_regular, rename_with_retry, sync_directory, write_atomic_sync,
};
use fl_base::{Error, Result, codes, json, strings};
use serde_json::Value;

/// What is at `path` itself; nothing when it is free.
pub fn info(path: &Path) -> Result<Option<Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(info) => Ok(Some(info)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(Error::file("read", path, error)),
    }
}

pub fn ensure_directory(path: &Path) -> Result<()> {
    if info(path)?.is_none() {
        create_dir_durable(path, Some(0o700))?;
    }
    if info(path)?.is_some_and(|info| info.is_dir()) {
        return Ok(());
    }
    Err(Error::invalid(format!(
        "Expected a regular migration directory: {}",
        path.display()
    )))
}

/// Removes a directory of the migration that was never finished.
pub fn clear(path: &Path) -> Result<()> {
    match fs::remove_dir_all(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            Err(Error::file("remove", path, error))
        }
        _ => Ok(()),
    }
}

/// The value in a file; nothing without the file and `INVALID_JSON` when it is no JSON.
pub fn read_json(path: &Path) -> Result<Option<Value>> {
    let mut bytes = Vec::new();
    match open_regular(path) {
        Err(error) if error.code == codes::NOT_FOUND => return Ok(None),
        file => file?
            .read_to_end(&mut bytes)
            .map_err(|error| Error::file("read", path, error))?,
    };
    json::parse(&strings::lossy(bytes)).map(Some)
}

pub fn durable_write(path: &Path, text: &str) -> Result<()> {
    if let Some(folder) = path.parent() {
        ensure_directory(folder)?;
    }
    write_atomic_sync(path, text.as_bytes(), Some(0o600))
}

/// The new name is on the disk before the old one goes.
pub fn durable_rename(source: &Path, target: &Path) -> Result<()> {
    rename_with_retry(source, target)?;
    let folders = [target.parent(), source.parent()];
    let changed = if folders[0] == folders[1] { 1 } else { 2 };
    folders
        .iter()
        .take(changed)
        .flatten()
        .try_for_each(|folder| sync_directory(folder))
}

pub fn read_link(path: &Path) -> Result<PathBuf> {
    fs::read_link(path).map_err(|error| Error::file("read", path, error))
}

/// What `mode_of` says of a file made for its owner alone.
pub const PRIVATE_FILE: u32 = if cfg!(windows) { 0o666 } else { 0o600 };

#[cfg(unix)]
pub fn mode_of(info: &Metadata) -> u32 {
    std::os::unix::fs::PermissionsExt::mode(&info.permissions()) & 0o777
}

/// Windows only knows whether a file can be written.
#[cfg(windows)]
pub fn mode_of(info: &Metadata) -> u32 {
    if info.permissions().readonly() {
        0o444
    } else {
        0o666
    }
}

pub fn set_mode(path: &Path, mode: u32) -> Result<()> {
    let set = || {
        let mut permissions = fs::metadata(path)?.permissions();
        #[cfg(unix)]
        std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, mode);
        #[cfg(windows)]
        permissions.set_readonly(mode & 0o222 == 0);
        fs::set_permissions(path, permissions)
    };
    set().map_err(|error| Error::file("change the mode of", path, error))
}

pub fn symlink(target: &str, path: &Path) -> Result<()> {
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(target, path);
    #[cfg(windows)]
    let made = {
        let folder = path.parent().unwrap_or(Path::new(""));
        if folder.join(target).is_dir() {
            std::os::windows::fs::symlink_dir(target, path)
        } else {
            std::os::windows::fs::symlink_file(target, path)
        }
    };
    made.map_err(|error| Error::file("link", path, error))
}
