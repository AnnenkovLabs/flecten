//! A bounded look at the source files of a workspace.

use std::path::Path;
use std::time::Instant;

use fl_base::fs::{EntryKind, read_dir_sorted};

/// How far a scan goes.
pub(crate) struct Scan {
    pub deadline: Instant,
    pub max_entries: usize,
    pub max_depth: usize,
    /// Directories listed between two looks at the limits.
    pub batch: usize,
    pub skip: &'static [&'static str],
    pub extensions: &'static [&'static str],
}

/// The extension of a file name in lower case, without the dot.
pub(crate) fn extension(name: &str) -> Option<String> {
    Path::new(name)
        .extension()
        .map(|ext| ext.to_string_lossy().to_lowercase())
}

/// Paths below `root` with `/`, level by level. Links are not followed.
pub(crate) fn source_files(root: &Path, scan: &Scan) -> Vec<String> {
    let mut files = Vec::new();
    let mut level = vec![(root.to_owned(), String::new())];
    let mut visited = 0;
    let spent = |visited: usize| visited >= scan.max_entries || Instant::now() >= scan.deadline;
    for depth in 0.. {
        if level.is_empty() || spent(visited) {
            break;
        }
        let mut next = Vec::new();
        for batch in level.chunks(scan.batch) {
            if spent(visited) {
                break;
            }
            for (folder, prefix) in batch {
                for entry in read_dir_sorted(folder).unwrap_or_default() {
                    visited += 1;
                    let relative = format!("{prefix}{}", entry.name);
                    match entry.kind {
                        EntryKind::Dir
                            if depth < scan.max_depth
                                && !scan.skip.contains(&entry.name.as_str()) =>
                        {
                            next.push((entry.path, format!("{relative}/")));
                        }
                        EntryKind::File
                            if extension(&entry.name)
                                .is_some_and(|ext| scan.extensions.contains(&ext.as_str())) =>
                        {
                            files.push(relative);
                        }
                        _ => {}
                    }
                }
            }
        }
        level = next;
    }
    files
}
