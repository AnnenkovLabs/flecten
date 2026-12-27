//! The changed files of a work tree, from the output of git.

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

use fl_base::fs::open_regular;
use fl_proto_services::git::{GitFile, GitFileState};

const TEXT_LIMIT: u64 = 1024 * 1024;
const INTERNAL: [&str; 4] = [
    ".flecten",
    ".flecten-scratch",
    ".liquid",
    ".flecten-migration",
];

/// Inserted and deleted lines.
pub(super) type Counts = (u64, u64);

pub(super) struct Change {
    pub file: GitFile,
    pub untracked: bool,
}

pub(super) fn numstat(output: &str) -> HashMap<&str, Counts> {
    let mut result = HashMap::new();
    let mut fields = output.split_terminator('\0');
    while let Some(field) = fields.next() {
        let mut parts = field.splitn(3, '\t');
        let (Some(plus), Some(minus), Some(mut path)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        // A rename leaves the path empty and gives the old and the new one as fields of their own.
        if path.is_empty() {
            fields.next();
            let Some(new) = fields.next() else { continue };
            path = new;
        }
        // Binary files have `-` in place of both numbers.
        result.insert(
            path,
            (plus.parse().unwrap_or(0), minus.parse().unwrap_or(0)),
        );
    }
    result
}

/// Lines of an untracked text file; nothing for links, binaries and large files.
pub(super) fn untracked_lines(path: &Path) -> Counts {
    let Ok(file) = open_regular(path) else {
        return (0, 0);
    };
    let mut bytes = Vec::new();
    if file.take(TEXT_LIMIT + 1).read_to_end(&mut bytes).is_err()
        || bytes.len() as u64 > TEXT_LIMIT
        || bytes.contains(&0)
        || std::str::from_utf8(&bytes).is_err()
    {
        return (0, 0);
    }
    let breaks = bytes.iter().filter(|byte| **byte == b'\n').count() as u64;
    let open = bytes.last().is_some_and(|byte| *byte != b'\n');
    (breaks + u64::from(open), 0)
}

fn ignored(path: &str) -> bool {
    path.split('/').any(|part| INTERNAL.contains(&part))
}

/// The entries of `status --porcelain=v2 -z`, without the folders of the harness itself.
pub(super) fn changed_files(fields: &[&str]) -> Vec<Change> {
    let mut changes = Vec::new();
    let mut fields = fields.iter();
    while let Some(entry) = fields.next() {
        let Some((kind, _)) = entry.split_once(' ') else {
            continue;
        };
        let offset = match kind {
            "?" => 1,
            "1" => 8,
            "2" => 9,
            "u" => 10,
            _ => continue,
        };
        let original = if kind == "2" { fields.next() } else { None };
        let parts: Vec<&str> = entry.splitn(offset + 1, ' ').collect();
        let path = parts.get(offset).copied().unwrap_or_default();
        if path.is_empty()
            || (kind == "2" && original.is_none_or(|original| original.is_empty()))
            || ignored(path)
            || original.is_some_and(|original| ignored(original))
        {
            continue;
        }
        let xy = if offset > 1 { parts[1] } else { "" };
        let state = match kind {
            "u" => GitFileState::Conflicted,
            "2" => GitFileState::Renamed,
            _ if xy.contains('D') => GitFileState::Deleted,
            "?" => GitFileState::Added,
            _ if xy.contains('A') => GitFileState::Added,
            _ => GitFileState::Modified,
        };
        changes.push(Change {
            file: GitFile {
                path: path.to_owned(),
                original: original.map(|original| (*original).to_owned()),
                state,
                insertions: 0,
                deletions: 0,
                partial: matches!(kind, "1" | "2") && !xy.starts_with('.') && !xy.ends_with('.'),
            },
            untracked: kind == "?",
        });
    }
    changes
}
