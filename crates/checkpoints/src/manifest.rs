//! `manifests/<id>.json`: reading, checking and writing one checkpoint.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use fl_base::fs::write_atomic_sync;
use fl_base::{Abort, Error, Result, hash, json, time};
use fl_ports::Checkpoint;
use fl_ports::codes::checkpoint as codes;

use crate::objects::{is_hash, remove_if_there};

const MANIFEST_MODE: u32 = 0o600;

fn is_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn base36(mut value: u64) -> String {
    let mut digits = Vec::new();
    loop {
        digits.push(char::from_digit((value % 36) as u32, 36).unwrap_or('0'));
        value /= 36;
        if value == 0 {
            break;
        }
    }
    digits.iter().rev().collect()
}

pub(crate) fn next_id() -> String {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed) + 1;
    let uuid = hash::uuid();
    format!(
        "cp_{}_{:0>4}_{}",
        base36(time::now_ms().max(0) as u64),
        base36(sequence),
        &uuid[..8]
    )
}

fn is_valid(manifest: &Checkpoint) -> bool {
    let date = |text: &str| time::parse_iso(text).is_some();
    is_id(&manifest.id)
        && date(&manifest.created_at)
        && !manifest.label.is_empty()
        && !manifest.tool.is_empty()
        && manifest.session_id.as_deref() != Some("")
        && manifest.finalized_at.as_deref().is_none_or(date)
        && manifest.started_at.as_deref().is_none_or(date)
        && manifest.files.iter().all(|file| {
            !file.path.is_empty()
                && file.before_hash.as_deref().is_none_or(is_hash)
                && file.after_hash.as_deref().is_none_or(is_hash)
                && file.mode.is_none_or(|mode| mode <= 0o777)
        })
}

pub(crate) fn read(dir: &Path, id: &str) -> Result<Checkpoint> {
    if !is_id(id) {
        return Err(Error::new(
            codes::INVALID_ID,
            format!("Invalid checkpoint id: {id}"),
        ));
    }
    let path = dir.join(format!("{id}.json"));
    let bytes = fs::read(&path).map_err(|error| match error.kind() {
        ErrorKind::NotFound => Error::new(
            codes::MANIFEST_MISSING,
            format!("Checkpoint not found: {id}"),
        ),
        _ => Error::file("read", &path, error),
    })?;
    json::parse_as::<Checkpoint>(&String::from_utf8_lossy(&bytes))
        .ok()
        .filter(is_valid)
        .ok_or_else(|| {
            Error::new(
                codes::MANIFEST_INVALID,
                format!("Invalid checkpoint manifest: {id}"),
            )
        })
}

/// Writes the manifest; a signal that stops meanwhile leaves none behind.
pub(crate) fn write(dir: &Path, manifest: &Checkpoint, signal: &Abort) -> Result<()> {
    signal.check()?;
    let text = format!(
        "{}\n",
        json::stringify_pretty(&serde_json::to_value(manifest)?)
    );
    let path = dir.join(format!("{}.json", manifest.id));
    write_atomic_sync(&path, text.as_bytes(), Some(MANIFEST_MODE))?;
    if let Err(stopped) = signal.check() {
        remove_if_there(&path)?;
        return Err(stopped);
    }
    Ok(())
}
