//! Lock files whose holder is named inside. A lock is published whole, so a reader never sees half
//! of one, and a dead one is removed by one process at a time.

use std::fs;
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use super::atomic::rename;
use crate::hash;

/// A cleanup that takes this long was left by a process that died in it.
const GUARD_STALE: Duration = Duration::from_secs(5);

/// The folder takes no lock file at all: the owner works without a lock rather than not at all.
#[cfg(unix)]
pub(super) fn is_unlockable(error: &io::Error) -> bool {
    use libc::{EACCES, EINVAL, ENOSYS, ENOTSUP, EOPNOTSUPP, EPERM, EROFS, EXDEV};
    [
        EACCES, EPERM, EROFS, ENOTSUP, EOPNOTSUPP, ENOSYS, EINVAL, EXDEV,
    ]
    .contains(&error.raw_os_error().unwrap_or(0))
}

/// Invalid function, access denied, other device, write protected, not supported, invalid argument.
#[cfg(windows)]
pub(super) fn is_unlockable(error: &io::Error) -> bool {
    [1, 5, 17, 19, 50, 87].contains(&error.raw_os_error().unwrap_or(0))
}

/// Publishes the lock in one step. False when somebody holds it.
pub(super) fn create(path: &Path, payload: &str) -> io::Result<bool> {
    let temp = beside(path, "tmp");
    let linked = write_new(&temp, payload).and_then(|()| fs::hard_link(&temp, path));
    let _ = fs::remove_file(&temp);
    match linked {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(false),
        // The filesystem has no hard links.
        Err(error) if is_unlockable(&error) => match write_new(path, payload) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(false),
            Err(error) => Err(error),
        },
        Err(error) => Err(error),
    }
}

/// Replaces the content of a lock that this process holds.
pub(super) fn replace(path: &Path, payload: &str) -> io::Result<()> {
    let temp = beside(path, "tmp");
    let replaced = write_new(&temp, payload).and_then(|()| rename(&temp, path));
    let _ = fs::remove_file(&temp);
    replaced
}

/// Removes a lock that `is_stale` condemns. False when another process is at it: ask again later.
/// The judgement is repeated under the guard, so a slow cleaner never removes a new live lock.
pub(super) fn clear_stale(path: &Path, is_stale: &dyn Fn(&Path) -> bool) -> io::Result<bool> {
    let guard = named(path, "takeover");
    let guarded = match write_new(&guard, "") {
        Ok(()) => true,
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            if age(&guard).is_some_and(|age| age >= GUARD_STALE) {
                let _ = fs::remove_file(&guard);
            }
            return Ok(false);
        }
        Err(error) if is_unlockable(&error) => false,
        Err(error) => return Err(error),
    };
    let cleared = move_away(path, is_stale);
    if guarded {
        let _ = fs::remove_file(&guard);
    }
    cleared.map(|()| true)
}

fn move_away(path: &Path, is_stale: &dyn Fn(&Path) -> bool) -> io::Result<()> {
    if !path.exists() || !is_stale(path) {
        return Ok(());
    }
    let aside = beside(path, "stale");
    match rename(path, &aside) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        result => result?,
    }
    if !is_stale(&aside) {
        // A process that does not know the guard took the lock in between: give it back.
        let restored = fs::hard_link(&aside, path);
        if restored.is_err() && !path.exists() {
            let _ = rename(&aside, path);
        }
    }
    let _ = fs::remove_file(&aside);
    Ok(())
}

/// How long ago the file was written; nothing for a missing file or a time in the future.
pub(super) fn age(path: &Path) -> Option<Duration> {
    let written = fs::metadata(path).and_then(|info| info.modified()).ok()?;
    SystemTime::now().duration_since(written).ok()
}

fn write_new(path: &Path, payload: &str) -> io::Result<()> {
    let mut options = super::options_with_mode(Some(0o600));
    options
        .write(true)
        .create_new(true)
        .open(path)?
        .write_all(payload.as_bytes())
}

fn beside(path: &Path, extension: &str) -> PathBuf {
    named(path, &format!("{}.{extension}", hash::uuid()))
}

fn named(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".");
    name.push(suffix);
    PathBuf::from(name)
}
