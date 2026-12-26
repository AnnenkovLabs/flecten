//! Where the targets of a destructive operation land.

use std::path::{Component, MAIN_SEPARATOR, Path, PathBuf};

use fl_base::Result;
use fl_base::paths::{canonical_path, resolve_from};

use super::{DestructiveMatch, DestructiveRule, Operands};
use crate::shell::ShellWord;

/// Where one target is. Only a target inside can be undone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TargetVerdict {
    /// `path` is relative to the workspace, `.` for all of it. With `glob` some entries of it.
    Inside {
        path: String,
        glob: bool,
    },
    Outside {
        path: PathBuf,
    },
    /// Its place is known only at run time.
    Unknown {
        word: String,
    },
    /// It takes the `.git` directory along.
    GitDir {
        path: String,
    },
}

/// Where the targets of a match land, for a command that starts in `cwd` of the workspace `root`.
/// Links are followed; both folders are absolute.
pub fn classify_targets(found: &DestructiveMatch, cwd: &Path, root: &Path) -> Vec<TargetVerdict> {
    let here = [ShellWord::plain(".")];
    let words = match found.rule.operands {
        Operands::Tree => here.as_slice(),
        _ if found.words.is_empty() && found.rule.empty_means_cwd => here.as_slice(),
        _ => found.words.as_slice(),
    };
    let mut verdicts = Vec::new();
    for directory in &found.directories {
        let directory = directory.as_ref().map(|path| resolve_from(cwd, path));
        for word in words {
            let verdict = classify(found.rule, word, directory.as_deref(), root);
            if !verdicts.contains(&verdict) {
                verdicts.push(verdict);
            }
        }
    }
    verdicts
}

fn classify(
    rule: &DestructiveRule,
    word: &ShellWord,
    from: Option<&Path>,
    root: &Path,
) -> TargetVerdict {
    let unknown = || TargetVerdict::Unknown {
        word: word.value.clone(),
    };
    if word.expands {
        return unknown();
    }
    let (text, pattern) = if word.glob {
        split_glob(&word.value)
    } else {
        (word.value.as_str(), None)
    };
    let absolute = match from {
        Some(from) => resolve_from(from, Path::new(text)),
        None if Path::new(text).is_absolute() => resolve_from(root, Path::new(text)),
        None => return unknown(),
    };
    if inside_of(root, &absolute).is_none() {
        return TargetVerdict::Outside { path: absolute };
    }
    // Deleting a link leaves what it leads to alone, but a path through it reaches there.
    let goes_through = word.glob || text.ends_with(std::path::is_separator) || text.ends_with('.');
    let walked = walk(from.unwrap_or(root), Path::new(text));
    let real = real_path(&walked, goes_through).and_then(|real| Ok((real, canonical_path(root)?)));
    let Ok((real, root)) = real else {
        return unknown();
    };
    let Some(path) = inside_of(&root, &real) else {
        return TargetVerdict::Outside { path: real };
    };
    if rule.deletes_git_dir && covers_git_dir(&path, pattern) {
        return TargetVerdict::GitDir { path };
    }
    TargetVerdict::Inside {
        path,
        glob: word.glob,
    }
}

/// `path` as the system reads it: `..` after a link leads to the parent of what the link names.
fn walk(from: &Path, path: &Path) -> PathBuf {
    let mut at = from.to_owned();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                at = canonical_path(&at).unwrap_or(at);
                at.pop();
            }
            part => at.push(part),
        }
    }
    at
}

fn real_path(path: &Path, whole: bool) -> Result<PathBuf> {
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) if !whole => Ok(canonical_path(parent)?.join(name)),
        _ => canonical_path(path),
    }
}

/// The folder before the first wildcard and the rest: `build/*.o` gives `build` and `*.o`.
fn split_glob(word: &str) -> (&str, Option<&str>) {
    let wildcard = word.find(['*', '?', '[']).unwrap_or(word.len());
    match word[..wildcard].rfind('/') {
        Some(0) => ("/", Some(&word[1..])),
        Some(slash) => (&word[..slash], Some(&word[slash + 1..])),
        None => (".", Some(word)),
    }
}

/// The path below `root`, `.` for the root itself.
fn inside_of(root: &Path, path: &Path) -> Option<String> {
    let inside = path.strip_prefix(root).ok()?.to_string_lossy();
    Some(if inside.is_empty() {
        ".".to_owned()
    } else {
        inside.into_owned()
    })
}

/// Whether deleting `path`, or what matches `pattern` in it, takes a `.git` directory along.
fn covers_git_dir(path: &str, pattern: Option<&str>) -> bool {
    let is_git = |part: &str| part.eq_ignore_ascii_case(".git");
    if path.split(MAIN_SEPARATOR).any(is_git)
        || pattern.is_some_and(|rest| rest.split('/').any(is_git))
    {
        return true;
    }
    path == "." && pattern.is_none_or(|rest| rest.starts_with('.'))
}
