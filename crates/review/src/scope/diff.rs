//! Parses a unified diff.

use super::{DiffStatus, ScopeFile};

const SECTION: &str = "diff --git ";

fn unquote(path: &str) -> &str {
    let clean = path.strip_suffix('\t').unwrap_or(path);
    // shortcut: git C-quotes paths with control characters; the quotes go, the escapes stay.
    clean
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .unwrap_or(clean)
}

fn side_path(value: &str, prefix: &str) -> Option<String> {
    let value = unquote(value);
    (value != "/dev/null").then(|| value.strip_prefix(prefix).unwrap_or(value).to_owned())
}

/// New-file start line of a hunk header such as `@@ -12,4 +15,6 @@`.
fn hunk_start(line: &str) -> Option<u64> {
    let rest = line.strip_prefix("@@ -")?;
    let (_, new) = rest.split_once(" +")?;
    let digits = new.bytes().take_while(u8::is_ascii_digit).count();
    Some(new[..digits].parse().unwrap_or(0))
}

fn add_changed(ranges: &mut Vec<(u64, u64)>, line: u64) {
    let at = line.max(1);
    match ranges.last_mut() {
        Some(last) if at <= last.1 + 1 => last.1 = last.1.max(at),
        _ => ranges.push((at, at)),
    }
}

/// The old version of one hunk: its lines, and for each the line of the new version it stood at.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OldLines {
    pub lines: Vec<String>,
    pub at: Vec<u64>,
}

/// What a patch holds that the current file no longer does.
pub fn old_hunks(patch: &str) -> Vec<OldLines> {
    let mut hunks: Vec<OldLines> = Vec::new();
    let mut cursor = 0;
    for line in patch.split('\n') {
        if let Some(start) = hunk_start(line) {
            cursor = start;
            hunks.push(OldLines::default());
            continue;
        }
        let Some(hunk) = hunks.last_mut() else {
            continue;
        };
        if line.starts_with('+') {
            cursor += 1;
        } else if let Some(text) = line.strip_prefix([' ', '-']) {
            hunk.lines.push(text.to_owned());
            hunk.at.push(cursor.max(1));
            cursor += u64::from(line.starts_with(' '));
        }
    }
    hunks
}

/// One section of a diff, with the flag of a binary file.
fn parse_section(lines: &[&str]) -> Option<(ScopeFile, bool)> {
    let (mut old_path, mut new_path, mut renamed_from, mut renamed_to) = (None, None, None, None);
    let (mut added, mut deleted, mut binary, mut in_hunk) = (false, false, false, false);
    let (mut additions, mut deletions, mut cursor) = (0u64, 0u64, 0u64);
    let mut changed = Vec::new();
    for line in lines.iter().skip(1) {
        if let Some(start) = hunk_start(line) {
            in_hunk = true;
            cursor = start;
        } else if !in_hunk {
            if line.starts_with("new file mode") {
                added = true;
            } else if line.starts_with("deleted file mode") {
                deleted = true;
            } else if let Some(from) = line.strip_prefix("rename from ") {
                renamed_from = Some(unquote(from).to_owned());
            } else if let Some(to) = line.strip_prefix("rename to ") {
                renamed_to = Some(unquote(to).to_owned());
            } else if line.starts_with("Binary files ") || *line == "GIT binary patch" {
                binary = true;
            } else if let Some(value) = line.strip_prefix("--- ") {
                old_path = side_path(value, "a/");
            } else if let Some(value) = line.strip_prefix("+++ ") {
                new_path = side_path(value, "b/");
            }
        } else if line.starts_with('+') {
            additions += 1;
            add_changed(&mut changed, cursor);
            cursor += 1;
        } else if line.starts_with('-') {
            deletions += 1;
            add_changed(&mut changed, cursor);
        } else if line.starts_with(' ') {
            cursor += 1;
        }
    }
    let header = || {
        let header = lines.first()?;
        let at = header.rfind(" b/")?;
        Some(unquote(&header[at + 3..]).to_owned())
    };
    let path = new_path
        .or(renamed_to)
        .or(old_path)
        .or_else(header)
        .filter(|p| !p.is_empty())?;
    let status = match (deleted, added, &renamed_from) {
        (true, ..) => DiffStatus::Deleted,
        (_, true, _) => DiffStatus::Added,
        (_, _, Some(_)) => DiffStatus::Renamed,
        _ => DiffStatus::Modified,
    };
    let file = ScopeFile {
        path,
        old_path: renamed_from.filter(|_| status == DiffStatus::Renamed),
        status,
        additions,
        deletions,
        changed: Some(changed),
        patch: Some(lines.join("\n")),
    };
    Some((file, binary))
}

/// Splits `git diff` output into files with their changed line ranges in the new version.
pub fn parse_unified_diff(text: &str) -> Vec<(ScopeFile, bool)> {
    let lines: Vec<&str> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    let starts: Vec<usize> = (0..lines.len())
        .filter(|&at| lines[at].starts_with(SECTION))
        .collect();
    let ends = starts.iter().skip(1).copied().chain([lines.len()]);
    starts
        .iter()
        .zip(ends)
        .filter_map(|(&from, to)| parse_section(&lines[from..to]))
        .collect()
}
