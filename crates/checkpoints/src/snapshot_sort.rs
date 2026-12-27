//! Which paths can be hashed, and what was on disk for those that cannot.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use tokio::time::Instant;

use crate::paths::mode_of;
use crate::snapshot_types::SnapshotLimits;
use crate::snapshots::{TIME_LIMIT, WORKSPACE_LIMIT};

const DEADLINE_BATCH: usize = 256;

/// The paths to hash, sorted out by what is on disk.
#[derive(Default)]
pub(crate) struct Sorted {
    pub ready: Vec<String>,
    /// Size and time of every path that was looked at.
    stamps: HashMap<String, String>,
    pub stale: HashMap<String, String>,
    pub forced: Vec<String>,
    /// The files looked at, with their permissions when not everyone may read them.
    pub modes: Vec<(String, Option<u32>)>,
}

impl Sorted {
    fn look_at_mode(&mut self, path: &str, info: &Option<fs::Metadata>) {
        let Some(info) = info.as_ref().filter(|info| info.is_file()) else {
            return;
        };
        let private = mode_of(info).filter(|mode| cfg!(unix) && mode & 0o004 == 0);
        self.modes.push((path.to_owned(), private));
    }

    pub(crate) fn give_up(&mut self, path: &str) {
        let stamp = self.stamps.get(path).cloned();
        self.stale.insert(
            path.to_owned(),
            stamp.unwrap_or_else(|| "missing".to_owned()),
        );
    }
}

/// The size of what is there when it is a file, and its stamp.
pub(crate) fn look(work_tree: &Path, path: &str) -> (Option<fs::Metadata>, String) {
    // A trailing slash is a nested repository.
    let info = (!path.ends_with('/'))
        .then(|| fs::symlink_metadata(work_tree.join(path)).ok())
        .flatten();
    let stamp = info.as_ref().map_or_else(
        || "missing".to_owned(),
        |info| format!("{}:{:?}", info.len(), info.modified().ok()),
    );
    (info, stamp)
}

pub(crate) fn sort_out(
    work_tree: &Path,
    limits: SnapshotLimits,
    paths: Vec<String>,
    forced: Vec<String>,
    deadline: Instant,
) -> Result<Sorted, &'static str> {
    let mut sorted = Sorted::default();
    let mut bytes: u64 = 0;
    let unfit = |path: &str, info: &Option<fs::Metadata>| {
        path.ends_with('/')
            || info
                .as_ref()
                .is_some_and(|info| !info.is_file() || info.len() > limits.max_file_bytes)
    };
    let seen: HashSet<&str> = paths.iter().map(String::as_str).collect();
    let extra: Vec<String> = forced
        .into_iter()
        .filter(|path| !seen.contains(path.as_str()))
        .collect();
    drop(seen);
    for (index, path) in paths.into_iter().enumerate() {
        if index % DEADLINE_BATCH == 0 && Instant::now() >= deadline {
            return Err(TIME_LIMIT);
        }
        let (info, stamp) = look(work_tree, &path);
        if let Some(info) = info.as_ref().filter(|info| info.is_file()) {
            bytes += info.len();
        }
        if bytes > limits.max_capture_bytes {
            return Err(WORKSPACE_LIMIT);
        }
        sorted.stamps.insert(path.clone(), stamp.clone());
        sorted.look_at_mode(&path, &info);
        if unfit(&path, &info) {
            sorted.stale.insert(path, stamp);
        } else {
            sorted.ready.push(path);
        }
    }
    let mut extra = extra.into_iter().enumerate();
    for (index, path) in &mut extra {
        if index % DEADLINE_BATCH == 0 && Instant::now() >= deadline {
            sorted.stale.insert(path, "timeout".to_owned());
            break;
        }
        let (info, stamp) = look(work_tree, &path);
        let size = info
            .as_ref()
            .filter(|info| info.is_file())
            .map(|info| info.len());
        let size = size.unwrap_or(0);
        sorted.stamps.insert(path.clone(), stamp.clone());
        let over =
            sorted.ready.len() >= limits.max_paths || bytes + size > limits.max_capture_bytes;
        if over || unfit(&path, &info) {
            sorted.stale.insert(path, stamp);
            continue;
        }
        bytes += size;
        sorted.look_at_mode(&path, &info);
        sorted.ready.push(path.clone());
        sorted.forced.push(path);
    }
    for (_, path) in extra {
        sorted.stale.insert(path, "timeout".to_owned());
    }
    Ok(sorted)
}
