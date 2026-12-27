//! Brings back one side of a checkpoint.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use fl_base::fs::write_atomic_sync;
use fl_base::hash::sha256_hex;
use fl_base::{Abort, Error, Result, time};
use fl_ports::{
    Checkpoint, CheckpointFile, CheckpointTarget, RestoreOptions, RestoreResult, RestoreSkip,
    RestoreSkipReason, is_env_file,
};

use crate::objects::{ObjectStore, remove_if_there};
use crate::paths::{mode_of, regular_file};

/// Settings and secrets: undo never rewrites them unless the user picks them explicitly.
const PROTECTED_ROOT_FILES: [&str; 2] = ["flecten.config.json", "liquid.config.json"];
const PROTECTED_ROOT_DIRS: [&str; 3] = [".flecten/", ".liquid/", ".flecten-migration/"];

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
        || is_env_file(name)
        || name == "secrets.json"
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
    // An unfinished checkpoint has no other side, so any difference may be one.
    if (!finalized || current != expected.as_deref()) && !options.force {
        return Plan::Skip(RestoreSkipReason::Conflict);
    }
    want.as_deref().map_or(Plan::Remove, Plan::Write)
}

fn current_hash(cwd: &Path, path: &str) -> Result<(PathBuf, Option<String>)> {
    let (absolute, info) = regular_file(cwd, path)?;
    let current = match info {
        Some(_) => Some(sha256_hex(
            &fs::read(&absolute).map_err(|error| Error::file("read", &absolute, error))?,
        )),
        None => None,
    };
    Ok((absolute, current))
}

/// The files of a forced restore that hold later edits. Blocks.
pub(crate) fn conflicts(
    manifest: &Checkpoint,
    target: CheckpointTarget,
    cwd: &Path,
    options: &RestoreOptions,
) -> Result<Vec<String>> {
    let unforced = RestoreOptions {
        force: false,
        ..options.clone()
    };
    let mut found = Vec::new();
    for file in &manifest.files {
        let only = options.paths.as_ref();
        if only.is_some_and(|only| !only.contains(&file.path)) {
            continue;
        }
        // What cannot be read as a file is left alone by the restore too.
        let Ok((_, current)) = current_hash(cwd, &file.path) else {
            continue;
        };
        let finalized = manifest.finalized_at.is_some();
        let plan = plan(file, target, finalized, current.as_deref(), &unforced);
        if matches!(plan, Plan::Skip(RestoreSkipReason::Conflict)) {
            found.push(file.path.clone());
        }
    }
    Ok(found)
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
    let born = time::parse_iso(manifest.started_at.as_ref().unwrap_or(&manifest.created_at));
    // What goes away goes first: it can stand where a file has to come back.
    let mut files: Vec<&CheckpointFile> = manifest.files.iter().collect();
    files.sort_by_key(|file| match target {
        CheckpointTarget::Before => file.before_hash.is_some(),
        CheckpointTarget::After => file.after_hash.is_some(),
    });
    for file in files {
        signal.check()?;
        let path = file.path.clone();
        if only
            .as_ref()
            .is_some_and(|only| !only.contains(path.as_str()))
        {
            continue;
        }
        let blocked = |path| RestoreSkip {
            path,
            reason: RestoreSkipReason::Blocked,
        };
        // A link or a folder in the way costs this file only, not the ones after it.
        let Ok((absolute, current)) = current_hash(cwd, &path) else {
            result.skipped.push(blocked(path));
            continue;
        };
        match plan(file, target, finalized, current.as_deref(), options) {
            Plan::Skip(reason) => result.skipped.push(RestoreSkip { path, reason }),
            // The step changed the permissions and nothing else.
            Plan::Unchanged if target == CheckpointTarget::Before && set_mode(&absolute, file) => {
                result.restored.push(path);
            }
            Plan::Unchanged => result.unchanged.push(path),
            Plan::Remove => match remove_if_there(&absolute) {
                Ok(()) => {
                    remove_made_folders(cwd, &absolute, born);
                    result.removed.push(path);
                }
                Err(_) => result.skipped.push(blocked(path)),
            },
            Plan::Write(hash) => {
                let content = objects.read(hash)?;
                match write_atomic_sync(&absolute, &content, file.mode) {
                    Ok(()) => result.restored.push(path),
                    Err(_) => result.skipped.push(blocked(path)),
                }
            }
        }
    }
    Ok(result)
}

/// Gives a file back its permissions when the step changed only those. Whether it did.
fn set_mode(path: &Path, file: &CheckpointFile) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let Some(mode) = file.mode.filter(|_| file.before_hash == file.after_hash) else {
            return false;
        };
        fs::metadata(path).is_ok_and(|info| mode_of(&info) != Some(mode))
            && fs::set_permissions(path, fs::Permissions::from_mode(mode)).is_ok()
    }
    #[cfg(not(unix))]
    {
        let _ = (path, file, mode_of);
        false
    }
}

/// Removes the folders above a removed file that the step made and that are empty now.
fn remove_made_folders(cwd: &Path, removed: &Path, born: Option<i64>) {
    /// The clock of a file system runs a few milliseconds behind.
    const LAG: i64 = 20;
    let Some(born) = born.and_then(|born| u64::try_from(born - LAG).ok()) else {
        return;
    };
    let born = UNIX_EPOCH + Duration::from_millis(born);
    let above = removed.ancestors().skip(1);
    for folder in above.take_while(|folder| *folder != cwd) {
        let made = fs::metadata(folder).and_then(|info| info.created());
        // `remove_dir` refuses a folder with anything in it.
        if made.is_ok_and(|made| made >= born) && fs::remove_dir(folder).is_ok() {
            continue;
        }
        break;
    }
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
