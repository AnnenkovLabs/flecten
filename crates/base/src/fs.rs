//! Files that survive a crash, are read within limits, and are written by one process at a time.
//! Calls without `Abort` block briefly; inside `task::blocking` or a short handler that is fine.

mod append;
mod atomic;
mod durable;
mod expired;
mod file_lock;
mod lock_file;
mod process_lock;
mod read;
mod walk;

pub use append::AppendFile;
pub use atomic::{rename_with_retry, write_atomic, write_atomic_sync};
pub use durable::{create_dir_durable, sync_directory};
pub use expired::expired_dirs;
pub use file_lock::FileLock;
pub use process_lock::{LockEndpoint, LockHolder, ProcessLock, read_process_lock};
pub use read::{open_regular, read_bounded, read_optional, read_start, read_text};
pub use walk::{EntryKind, Visit, WalkEntry, WalkLimits, read_dir_sorted, walk};

use std::fs::OpenOptions;

/// Options that create a file with `mode` where the system has modes.
fn options_with_mode(mode: Option<u32>) -> OpenOptions {
    #[allow(unused_mut)]
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    if let Some(mode) = mode {
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, mode);
    }
    #[cfg(not(unix))]
    let _ = mode;
    options
}

/// Gives an open file exactly `mode`, whatever the umask of the process.
fn set_mode(file: &std::fs::File, mode: Option<u32>) -> std::io::Result<()> {
    #[cfg(unix)]
    if let Some(mode) = mode {
        file.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(mode))?;
    }
    #[cfg(not(unix))]
    let _ = (file, mode);
    Ok(())
}
