//! A search of every file below a folder, on all processors.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use fl_base::{Abort, Result};
use ignore::WalkState;

use super::file::{FileOptions, Record, left_out, search_file};
use super::pattern::Pattern;
use crate::walk::{WalkOptions, relative, walker};

/// Text of matches after which a search stops.
pub(super) const MAX_COLLECT: usize = 2 * 1024 * 1024;
/// What a line costs besides its text.
const LINE_OVERHEAD: usize = 100;

pub(super) struct FileHits {
    /// Below the searched folder, with `/`.
    pub relative: String,
    pub path: PathBuf,
    pub records: Vec<Record>,
}

/// Files with matches in the order of their paths, whether the limit left some out, and the files
/// that were too large for the pattern.
pub(super) fn search_tree(
    root: &Path,
    walk: &WalkOptions<'_>,
    pattern: &Pattern,
    options: FileOptions,
    signal: &Abort,
) -> Result<(Vec<FileHits>, bool, Vec<String>)> {
    let found = Mutex::new(Vec::new());
    let large = Mutex::new(Vec::new());
    let failure = Mutex::new(None);
    let bytes = AtomicUsize::new(0);
    walker(root, walk)?.build_parallel().run(|| {
        Box::new(|entry| {
            if signal.is_aborted() || bytes.load(Ordering::Relaxed) > MAX_COLLECT {
                return WalkState::Quit;
            }
            let Ok(entry) = entry else {
                return WalkState::Continue;
            };
            if !entry.file_type().is_some_and(|kind| kind.is_file()) {
                return WalkState::Continue;
            }
            if left_out(pattern, entry.path()) {
                large
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(entry.into_path());
                return WalkState::Continue;
            }
            match search_file(pattern, entry.path(), options) {
                Ok(records) if records.is_empty() => {}
                Ok(records) => {
                    let size: usize = records
                        .iter()
                        .flat_map(|record| &record.lines)
                        .map(|line| line.len() + LINE_OVERHEAD)
                        .sum();
                    bytes.fetch_add(size, Ordering::Relaxed);
                    found
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .push(FileHits {
                            relative: relative(root, entry.path()),
                            path: entry.into_path(),
                            records,
                        });
                }
                // An unreadable file does not spoil the search; a pattern that cannot run does.
                Err(error) if error.code == fl_base::codes::INVALID_INPUT => {
                    *failure.lock().unwrap_or_else(PoisonError::into_inner) = Some(error);
                    return WalkState::Quit;
                }
                Err(_) => {}
            }
            WalkState::Continue
        })
    });
    signal.check()?;
    if let Some(error) = failure.into_inner().unwrap_or_else(PoisonError::into_inner) {
        return Err(error);
    }
    let mut found: Vec<FileHits> = found.into_inner().unwrap_or_else(PoisonError::into_inner);
    found.sort_by(|left, right| left.relative.cmp(&right.relative));
    let capped = bytes.load(Ordering::Relaxed) > MAX_COLLECT;
    let mut large: Vec<PathBuf> = large.into_inner().unwrap_or_else(PoisonError::into_inner);
    large.sort();
    let large = large.iter().map(|path| relative(root, path)).collect();
    Ok((found, capped, large))
}
