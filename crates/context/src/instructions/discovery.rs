//! Finds the instruction files of subfolders, within fixed limits.

use std::path::{Path, PathBuf};

use fl_base::strings::locale_compare;

const IGNORED_DIRECTORIES: [&str; 5] = ["node_modules", "dist", "build", "coverage", "vendor"];
const MAX_DIRECTORIES: usize = 1_000;
const MAX_ENTRIES: usize = 10_000;

#[derive(Default)]
pub(super) struct Found {
    pub paths: Vec<PathBuf>,
    pub limited: bool,
    directories: usize,
    entries: usize,
}

fn walk(folder: &Path, depth: usize, max_depth: usize, max_files: usize, found: &mut Found) {
    if depth > max_depth {
        return;
    }
    if found.directories >= MAX_DIRECTORIES
        || found.entries >= MAX_ENTRIES
        || found.paths.len() >= max_files
    {
        found.limited = true;
        return;
    }
    found.directories += 1;
    let Ok(listing) = std::fs::read_dir(folder) else {
        found.limited = true;
        return;
    };
    let mut children = Vec::new();
    for entry in listing {
        let Ok(entry) = entry else {
            found.limited = true;
            return;
        };
        if found.entries >= MAX_ENTRIES {
            found.limited = true;
            break;
        }
        found.entries += 1;
        if let Ok(kind) = entry.file_type() {
            children.push((
                entry.file_name().to_string_lossy().into_owned(),
                entry.path(),
                kind,
            ));
        }
    }
    children.sort_by(|a, b| locale_compare(&a.0, &b.0));
    for (name, path, kind) in children {
        if found.paths.len() >= max_files {
            found.limited = true;
            return;
        }
        // The kind of the entry itself, so links are neither files nor folders here.
        if kind.is_dir() {
            if !name.starts_with('.') && !IGNORED_DIRECTORIES.contains(&name.as_str()) {
                walk(&path, depth + 1, max_depth, max_files, found);
            }
        } else if kind.is_file() && (name == "AGENTS.md" || name == "CLAUDE.md") {
            found.paths.push(path);
        }
    }
}

/// Instruction files below `root`, the shallowest first.
pub(super) fn discover_nested_instructions(
    root: &Path,
    max_depth: usize,
    max_files: usize,
) -> Found {
    let mut found = Found::default();
    walk(root, 1, max_depth, max_files, &mut found);
    found.paths.sort_by(|a, b| {
        a.components()
            .count()
            .cmp(&b.components().count())
            .then_with(|| locale_compare(&a.to_string_lossy(), &b.to_string_lossy()))
    });
    found
}
