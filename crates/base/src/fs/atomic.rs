use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use super::durable::{create_dir_durable, parent_of, sync_directory};
use crate::{Abort, BoxFuture, Error, Result, hash, task};

/// Moves `source` over `target`. Windows readers and antivirus can briefly deny it, so it is tried
/// there for a second; the old file stays intact until it works.
pub fn rename_with_retry(source: &Path, target: &Path) -> Result<()> {
    rename(source, target).map_err(|error| Error::file("replace", target, error))
}

#[cfg(unix)]
pub(super) fn rename(source: &Path, target: &Path) -> io::Result<()> {
    fs::rename(source, target)
}

#[cfg(windows)]
pub(super) fn rename(source: &Path, target: &Path) -> io::Result<()> {
    use std::time::{Duration, Instant};
    /// Access denied, sharing violation, lock violation.
    const BUSY: [i32; 3] = [5, 32, 33];
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        match fs::rename(source, target) {
            Err(error)
                if BUSY.contains(&error.raw_os_error().unwrap_or(0))
                    && Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_millis(20));
            }
            result => return result,
        }
    }
}

/// Replaces the content of `path` in one step: a reader sees the old file or the new one, and an
/// acknowledged write survives a power loss. Missing directories are created. With `mode` the file
/// has exactly that mode before it takes its name, so a secret is never readable by others.
pub fn write_atomic_sync(path: &Path, data: &[u8], mode: Option<u32>) -> Result<()> {
    write(path, data, mode, &Abort::new())
}

/// `write_atomic_sync` off the async threads. The signal counts until the file takes its name.
pub fn write_atomic(
    path: &Path,
    data: Vec<u8>,
    mode: Option<u32>,
    abort: &Abort,
) -> BoxFuture<'static, Result<()>> {
    let path = path.to_owned();
    let abort = abort.clone();
    task::blocking(
        "write file",
        Box::new(move || write(&path, &data, mode, &abort)),
    )
}

fn write(path: &Path, data: &[u8], mode: Option<u32>, abort: &Abort) -> Result<()> {
    abort.check()?;
    let directory = parent_of(path);
    create_dir_durable(directory, None)?;
    let temp = Temp(directory.join(temp_name(path)));
    abort.check()?;
    write_synced(&temp.0, data, mode).map_err(|error| Error::file("write", path, error))?;
    abort.check()?;
    rename_with_retry(&temp.0, path)?;
    sync_directory(directory)
}

fn write_synced(path: &Path, data: &[u8], mode: Option<u32>) -> io::Result<()> {
    let mut file = super::options_with_mode(mode)
        .write(true)
        .create_new(true)
        .open(path)?;
    file.write_all(data)?;
    super::set_mode(&file, mode)?;
    file.sync_all()
}

/// A file name holds at most 255 bytes, so a long one appears only with its start.
fn temp_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    format!(
        ".{}.{}.tmp",
        crate::truncate::cut_head(&name, 100),
        hash::uuid()
    )
}

/// The temporary file, gone at the end unless it became the real one.
struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
