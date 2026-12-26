use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::{Error, Result};

/// Folders directly in `root` with a name that `valid` accepts and last changed before `cutoff`
/// (epoch milliseconds); none when `root` does not exist. Blocks.
pub fn expired_dirs(root: &Path, cutoff: i64, valid: fn(&str) -> bool) -> Result<Vec<PathBuf>> {
    let fail = |error| Error::file("read", root, error);
    let entries = match std::fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(fail(error)),
    };
    let mut expired = Vec::new();
    for entry in entries {
        let entry = entry.map_err(fail)?;
        let named = entry.file_name().to_str().is_some_and(valid);
        if !named || !entry.file_type().map_err(fail)?.is_dir() {
            continue;
        }
        let modified = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .map_err(fail)?;
        let before = modified
            .duration_since(UNIX_EPOCH)
            .is_ok_and(|age| (age.as_millis() as i64) < cutoff);
        if before {
            expired.push(entry.path());
        }
    }
    expired.sort();
    Ok(expired)
}
