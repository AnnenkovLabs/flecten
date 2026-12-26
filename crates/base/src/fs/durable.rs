use std::fs::{self, File};
use std::io;
use std::path::Path;

use crate::{Error, Result};

/// Makes created, replaced or removed names of a directory survive a power loss. Filesystems that
/// cannot sync a directory are accepted: the files in them are still synced.
pub fn sync_directory(path: &Path) -> Result<()> {
    match open_directory(path).and_then(|directory| directory.sync_all()) {
        Err(error) if !is_unsupported(&error) => Err(Error::file("sync", path, error)),
        _ => Ok(()),
    }
}

/// Creates a directory and its missing parents, and syncs every new name before returning.
/// `mode` applies to the new ones.
pub fn create_dir_durable(path: &Path, mode: Option<u32>) -> Result<()> {
    let fail = |error| Error::file("create", path, error);
    match create_dir(path, mode) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists && path.is_dir() => {
            return Ok(());
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let Some(parent) = path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
            else {
                return Err(fail(error));
            };
            create_dir_durable(parent, mode)?;
            match create_dir(path, mode) {
                Err(error) if error.kind() != io::ErrorKind::AlreadyExists => {
                    return Err(fail(error));
                }
                _ => {}
            }
        }
        Err(error) => return Err(fail(error)),
    }
    sync_directory(path)?;
    sync_directory(parent_of(path))
}

/// The directory that holds `path`; `.` for a bare name.
pub(super) fn parent_of(path: &Path) -> &Path {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

#[cfg(unix)]
fn create_dir(path: &Path, mode: Option<u32>) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    let mut builder = fs::DirBuilder::new();
    if let Some(mode) = mode {
        builder.mode(mode);
    }
    builder.create(path)
}

#[cfg(windows)]
fn create_dir(path: &Path, _mode: Option<u32>) -> io::Result<()> {
    fs::create_dir(path)
}

#[cfg(unix)]
fn open_directory(path: &Path) -> io::Result<File> {
    File::open(path)
}

/// Windows opens a directory only as a backup operation, and flushes it only through a writable
/// handle.
#[cfg(windows)]
fn open_directory(path: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    fs::OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
}

/// FUSE, NFS, WSL and read-only mounts may refuse to sync a directory.
#[cfg(unix)]
fn is_unsupported(error: &io::Error) -> bool {
    [
        libc::EINVAL,
        libc::ENOTSUP,
        libc::EOPNOTSUPP,
        libc::ENOSYS,
        libc::EROFS,
    ]
    .contains(&error.raw_os_error().unwrap_or(0))
}

/// Access denied (5), invalid function (1), not supported (50), write protected (19).
#[cfg(windows)]
fn is_unsupported(error: &io::Error) -> bool {
    [1, 5, 19, 50].contains(&error.raw_os_error().unwrap_or(0))
}
