use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};

use crate::strings::locale_compare;
use crate::{Abort, Error, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    File,
    Dir,
    Symlink,
    Other,
}

#[derive(Clone, Debug)]
pub struct WalkEntry {
    pub path: PathBuf,
    /// The path below the root, with `/` on every system.
    pub relative: String,
    pub name: String,
    pub kind: EntryKind,
    /// Zero for the entries of the root.
    pub depth: usize,
}

/// What to do after an entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visit {
    Continue,
    /// Leaves out the content of this directory.
    Skip,
    Stop,
}

#[derive(Clone, Copy, Debug)]
pub struct WalkLimits {
    /// The deepest level whose entries are visited; zero is the root's own.
    pub depth: usize,
    pub entries: usize,
}

/// The entries of one directory, in the order of `locale_compare`.
pub fn read_dir_sorted(path: &Path) -> Result<Vec<WalkEntry>> {
    entries(path, "", 0).map_err(|error| Error::file("read", path, error))
}

/// Visits everything below `root`, level by level and sorted by name. Symbolic links are reported
/// and never followed; a directory that cannot be read counts as empty, except the root. Says
/// whether a limit left something out.
pub fn walk(
    root: &Path,
    limits: WalkLimits,
    abort: &Abort,
    visit: &mut dyn FnMut(&WalkEntry) -> Visit,
) -> Result<bool> {
    let mut left = limits.entries;
    let mut limited = false;
    let mut waiting = VecDeque::new();
    let mut siblings = read_dir_sorted(root)?;
    loop {
        for entry in siblings {
            let Some(rest) = left.checked_sub(1) else {
                return Ok(true);
            };
            left = rest;
            match visit(&entry) {
                Visit::Stop => return Ok(limited),
                Visit::Continue if entry.kind == EntryKind::Dir => {
                    if entry.depth < limits.depth {
                        waiting.push_back(entry);
                    } else {
                        limited = true;
                    }
                }
                Visit::Continue | Visit::Skip => {}
            }
        }
        abort.check()?;
        let Some(next) = waiting.pop_front() else {
            return Ok(limited);
        };
        siblings = entries(&next.path, &next.relative, next.depth + 1).unwrap_or_default();
    }
}

fn entries(directory: &Path, relative: &str, depth: usize) -> std::io::Result<Vec<WalkEntry>> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let kind = match entry.file_type() {
            Ok(kind) if kind.is_symlink() => EntryKind::Symlink,
            Ok(kind) if kind.is_dir() => EntryKind::Dir,
            Ok(kind) if kind.is_file() => EntryKind::File,
            _ => EntryKind::Other,
        };
        let relative = if relative.is_empty() {
            name.clone()
        } else {
            format!("{relative}/{name}")
        };
        entries.push(WalkEntry {
            path: entry.path(),
            relative,
            name,
            kind,
            depth,
        });
    }
    entries.sort_by(|left, right| locale_compare(&left.name, &right.name));
    Ok(entries)
}
