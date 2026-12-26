use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use fl_base::fs::open_regular;
use fl_base::{Abort, Result, strings};

const MAX_MEMORY_BYTES: u64 = 2 * 1024 * 1024;

/// The text of a small regular file that is no link; nothing for anything else.
pub(crate) fn regular_text(path: &Path) -> Option<String> {
    let file = open_regular(path).ok()?;
    let size = file.metadata().ok()?.len();
    if size == 0 || size > MAX_MEMORY_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_MEMORY_BYTES).read_to_end(&mut bytes).ok()?;
    Some(strings::lossy(bytes))
}

/// The files under `root` that `wanted` accepts, sorted. Links and caches are not followed.
pub(crate) fn matching_files(
    root: &Path,
    abort: &Abort,
    wanted: &dyn Fn(&Path) -> bool,
    max_depth: usize,
) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    if fs::symlink_metadata(root).is_ok_and(|info| info.is_dir()) {
        visit(root, max_depth, abort, wanted, &mut found)?;
    }
    found.sort();
    Ok(found)
}

fn visit(
    directory: &Path,
    depth_left: usize,
    abort: &Abort,
    wanted: &dyn Fn(&Path) -> bool,
    found: &mut Vec<PathBuf>,
) -> Result<()> {
    abort.check()?;
    let Ok(entries) = fs::read_dir(directory) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() {
            let name = entry.file_name();
            let skipped = ["node_modules", ".git", "cache", "tmp", "checkpoints"];
            if depth_left > 0 && !skipped.iter().any(|skip| name == *skip) {
                visit(&path, depth_left - 1, abort, wanted, found)?;
            }
        } else if kind.is_file() && wanted(&path) {
            found.push(path);
        }
    }
    Ok(())
}

/// Whether the file name ends in one of the extensions.
pub(crate) fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .is_some_and(|extension| extensions.iter().any(|wanted| extension == *wanted))
}

/// The last part of a path as text.
pub(crate) fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}
