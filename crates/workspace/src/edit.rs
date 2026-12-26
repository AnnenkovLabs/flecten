//! Saving a file the editor has open.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use fl_base::encoding::sample_file;
use fl_base::fs::write_atomic_sync;
use fl_base::{BoxFuture, Error, Result, hash, utf16};
use serde::Deserialize;
use serde_json::Value;

use crate::preview::{FilePreview, PREVIEW_BYTES, TOO_LARGE, read_preview};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Save {
    path: String,
    text: String,
    expected_hash: String,
}

static SAVES: Mutex<()> = Mutex::new(());

const CHANGED: &str = "File changed on disk. Reload before saving.";

fn parse(input: Value) -> Result<Save> {
    let save: Save = crate::command(input, "file save")?;
    crate::check_path(&save.path)?;
    let hash = &save.expected_hash;
    if hash.len() != 64
        || !hash
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(Error::invalid(
            "Invalid file save: expectedHash must be a SHA-256 hash",
        ));
    }
    if utf16::len(&save.text) > PREVIEW_BYTES || save.text.len() > PREVIEW_BYTES {
        return Err(Error::invalid(TOO_LARGE));
    }
    Ok(save)
}

pub(crate) fn save(cwd: &Path, path: &str, text: &str, expected: &str) -> Result<FilePreview> {
    let _turn = SAVES.lock().unwrap_or_else(PoisonError::into_inner);
    let (root, target) = crate::resolve_in_project(cwd, path)?;
    let full = target.to_string_lossy();
    let current = read_preview(&root, &full)?;
    let Some(hash_now) = current.hash else {
        let reason = current.read_only_reason.unwrap_or("Read-only file.");
        return Err(Error::invalid(reason));
    };
    if hash_now != expected {
        return Err(Error::invalid(CHANGED));
    }
    let info = std::fs::metadata(&target).map_err(|error| Error::file("read", &target, error))?;
    if !info.is_file() || info.len() > PREVIEW_BYTES as u64 {
        return Err(Error::invalid(CHANGED));
    }
    let before = sample_file(&target, info.len(), PREVIEW_BYTES)?;
    if hash::sha256_hex(&before) != expected {
        return Err(Error::invalid(CHANGED));
    }
    let bom: &[u8] = if before.starts_with(&[0xef, 0xbb, 0xbf]) {
        &before[..3]
    } else {
        &[]
    };
    let data = [bom, text.as_bytes()].concat();
    if data.len() > PREVIEW_BYTES {
        return Err(Error::invalid(TOO_LARGE));
    }
    #[cfg(unix)]
    let mode = Some(std::os::unix::fs::PermissionsExt::mode(&info.permissions()) & 0o777);
    #[cfg(not(unix))]
    let mode = None;
    // ponytail: optimistic saves protect edits since the file was opened; locking the file system
    // would be needed to keep another program out during the final rename.
    write_atomic_sync(&target, &data, mode)?;
    read_preview(&root, &full)
}

/// Writes `{path, text, expectedHash}`. Existing files only: the editor cannot silently create a
/// stale or renamed path.
pub fn save_project_file(cwd: PathBuf, input: Value) -> BoxFuture<'static, Result<FilePreview>> {
    crate::on_disk(move || {
        let request = parse(input)?;
        save(&cwd, &request.path, &request.text, &request.expected_hash)
    })
}
