//! Brings back one side of a checkpoint.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use fl_base::fs::write_atomic_sync;
use fl_base::hash::sha256_hex;
use fl_base::{Abort, Error, Result};
use fl_ports::{
    Checkpoint, CheckpointFile, CheckpointTarget, RestoreOptions, RestoreResult, RestoreSkip,
    RestoreSkipReason,
};

use crate::objects::{ObjectStore, remove_if_there};
use crate::paths::regular_file;

/// Settings and secrets: undo never rewrites them unless the user picks them explicitly.
const PROTECTED_ROOT_FILES: [&str; 2] = ["flecten.config.json", "liquid.config.json"];
const PROTECTED_ROOT_DIRS: [&str; 3] = [".flecten/", ".liquid/", ".flecten-migration/"];
const PROTECTED_NAMES: [&str; 6] = [
    ".env",
    ".env.local",
    ".env.development",
    ".env.production",
    ".env.test",
    "secrets.json",
];

/// The case never counts: Windows and macOS open `.ENV` as `.env`.
fn is_protected(path: &str) -> bool {
    let mut path = path.to_lowercase();
    if cfg!(windows) {
        path = path.replace('\\', "/");
    }
    let path = path.as_str();
    let name = path.rsplit('/').next().unwrap_or(path);
    PROTECTED_ROOT_FILES.contains(&path)
        || PROTECTED_ROOT_DIRS.iter().any(|dir| path.starts_with(dir))
        || PROTECTED_NAMES.contains(&name)
}

enum Plan<'a> {
    Write(&'a str),
    Remove,
    Unchanged,
    Skip(RestoreSkipReason),
}

fn plan<'a>(
    file: &'a CheckpointFile,
    target: CheckpointTarget,
    finalized: bool,
    current: Option<&str>,
    options: &RestoreOptions,
) -> Plan<'a> {
    if is_protected(&file.path) && !options.include_protected {
        return Plan::Skip(RestoreSkipReason::Protected);
    }
    let (want, expected) = match target {
        CheckpointTarget::Before => (&file.before_hash, &file.after_hash),
        CheckpointTarget::After => (&file.after_hash, &file.before_hash),
    };
    if current == want.as_deref() {
        return Plan::Unchanged;
    }
    // After the checkpoint the file should hold the other side; anything else is a later edit.
    if finalized && current != expected.as_deref() && !options.force {
        return Plan::Skip(RestoreSkipReason::Conflict);
    }
    want.as_deref().map_or(Plan::Remove, Plan::Write)
}

/// Files edited after the checkpoint are left alone unless `force` is set. Blocks.
pub(crate) fn restore(
    manifest: &Checkpoint,
    target: CheckpointTarget,
    cwd: &Path,
    objects: &ObjectStore,
    options: &RestoreOptions,
    signal: &Abort,
) -> Result<RestoreResult> {
    let only: Option<HashSet<&str>> = options
        .paths
        .as_ref()
        .map(|paths| paths.iter().map(String::as_str).collect());
    let mut result = RestoreResult {
        id: manifest.id.clone(),
        target,
        restored: Vec::new(),
        removed: Vec::new(),
        unchanged: Vec::new(),
        skipped: Vec::new(),
    };
    let finalized = manifest.finalized_at.is_some();
    for file in &manifest.files {
        signal.check()?;
        let path = file.path.clone();
        if only
            .as_ref()
            .is_some_and(|only| !only.contains(path.as_str()))
        {
            continue;
        }
        let (absolute, info) = regular_file(cwd, &path)?;
        let current = match info {
            Some(_) => Some(sha256_hex(
                &fs::read(&absolute).map_err(|error| Error::file("read", &absolute, error))?,
            )),
            None => None,
        };
        match plan(file, target, finalized, current.as_deref(), options) {
            Plan::Skip(reason) => result.skipped.push(RestoreSkip { path, reason }),
            Plan::Unchanged => result.unchanged.push(path),
            Plan::Remove => {
                remove_if_there(&absolute)?;
                result.removed.push(path);
            }
            Plan::Write(hash) => {
                write_atomic_sync(&absolute, &objects.read(hash)?, file.mode)?;
                result.restored.push(path);
            }
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::is_protected;

    #[test]
    fn settings_and_secrets_are_protected_in_any_case() {
        for path in [
            ".ENV",
            "sub/SECRETS.json",
            "Flecten.config.json",
            ".Flecten/state.json",
        ] {
            assert!(is_protected(path), "{path}");
        }
        assert_eq!(is_protected(".flecten\\secrets.json"), cfg!(windows));
        assert!(!is_protected("src/env.rs"));
    }
}
