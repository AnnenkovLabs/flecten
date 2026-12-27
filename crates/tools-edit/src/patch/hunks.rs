//! Puts the hunks of one file into its text.

use fl_base::strings::{is_space, trim};
use fl_base::utf16;
use fl_text::{Hunk, HunkLineKind};
use fl_tool_util::normalize_unicode_punctuation;

use crate::edit::with_endings;
use crate::indent::uniform_shift;

type Same = fn(&str, &str) -> bool;

fn exact(a: &str, b: &str) -> bool {
    a == b
}

fn trim_end(a: &str, b: &str) -> bool {
    a.trim_end_matches(is_space) == b.trim_end_matches(is_space)
}

fn trimmed(a: &str, b: &str) -> bool {
    trim(a) == trim(b)
}

fn punctuation_end(a: &str, b: &str) -> bool {
    normalize_unicode_punctuation(a.trim_end_matches(is_space))
        == normalize_unicode_punctuation(b.trim_end_matches(is_space))
}

fn punctuation(a: &str, b: &str) -> bool {
    normalize_unicode_punctuation(trim(a)) == normalize_unicode_punctuation(trim(b))
}

fn fits(lines: &[String], expected: &[&str], start: usize, same: Same) -> bool {
    lines
        .get(start..start + expected.len())
        .is_some_and(|block| {
            block
                .iter()
                .zip(expected)
                .all(|(actual, expected)| same(actual, expected))
        })
}

fn find_sequence(
    lines: &[String],
    expected: &[&str],
    from: usize,
    eof: bool,
    same: Same,
) -> Option<usize> {
    let last = lines.len().checked_sub(expected.len())?;
    if eof && last >= from && fits(lines, expected, last, same) {
        return Some(last);
    }
    (from..=last).find(|&start| fits(lines, expected, start, same))
}

/// The line an `@@` anchor names: at or after `from`, else before it.
fn find_anchor(lines: &[String], anchor: &str, from: usize) -> Option<usize> {
    const FORMS: [Same; 4] = [exact, trim_end, trimmed, punctuation];
    let from = from.min(lines.len());
    [from..lines.len(), 0..from].into_iter().find_map(|range| {
        FORMS
            .iter()
            .find_map(|same| range.clone().find(|&at| same(&lines[at], anchor)))
    })
}

struct Found {
    at: usize,
    replacement: Vec<String>,
}

/// The block at `start` when only its indentation differs, with the replacement moved the same way.
fn shifted(
    lines: &[String],
    expected: &[&str],
    replacement: &[&str],
    start: usize,
) -> Option<Found> {
    let block = lines.get(start..start + expected.len())?;
    let (shift, _) = uniform_shift(block.iter().map(String::as_str), expected)?;
    Some(Found {
        at: start,
        replacement: replacement.iter().map(|line| shift.apply(line)).collect(),
    })
}

fn owned(at: usize, replacement: &[&str]) -> Found {
    Found {
        at,
        replacement: replacement.iter().map(|&line| line.to_owned()).collect(),
    }
}

fn locate(
    lines: &[String],
    expected: &[&str],
    replacement: &[&str],
    from: usize,
    eof: bool,
) -> Option<Found> {
    let find = |same| find_sequence(lines, expected, from, eof, same);
    if let Some(at) = find(exact).or_else(|| find(trim_end)) {
        return Some(owned(at, replacement));
    }
    let at_end = lines
        .len()
        .checked_sub(expected.len())
        .filter(|&start| eof && start >= from)
        .and_then(|start| shifted(lines, expected, replacement, start));
    if at_end.is_some() {
        return at_end;
    }
    let mut candidates =
        (from..lines.len()).filter_map(|start| shifted(lines, expected, replacement, start));
    let unique = candidates.next().filter(|_| candidates.next().is_none());
    unique.or_else(|| find(punctuation_end).map(|at| owned(at, replacement)))
}

/// Lines a hunk already wrote, as `start..end`; an earlier hunk must not change them again.
type Span = (usize, usize);

fn overlaps(applied: &[Span], start: usize, length: usize) -> bool {
    let end = start + length;
    applied.iter().any(|&(from, to)| {
        if from == to {
            start < from && end > from
        } else {
            start < to && end > from
        }
    })
}

fn record(applied: &mut Vec<Span>, at: usize, deleted: usize, inserted: usize) {
    for span in applied.iter_mut() {
        if span.0 >= at + deleted {
            span.0 = span.0 + inserted - deleted;
            span.1 = span.1 + inserted - deleted;
        }
    }
    applied.push((at, at + inserted));
}

/// A hunk that stands above the previous one: it is taken only from one possible place.
/// The error lists the places.
fn find_earlier(
    lines: &[String],
    expected: &[&str],
    replacement: &[&str],
    limit: usize,
    applied: &[Span],
) -> Result<Option<Found>, Vec<usize>> {
    let Some(last) = lines.len().checked_sub(expected.len()) else {
        return Ok(None);
    };
    let starts = || (0..limit.min(last + 1)).filter(|&at| !overlaps(applied, at, expected.len()));
    let only = |mut found: Vec<Found>| match found.len() {
        0 => Ok(None),
        1 => Ok(found.pop()),
        _ => Err(found.iter().map(|hit| hit.at).collect()),
    };
    let alike = |same: Same| {
        only(
            starts()
                .filter(|&at| fits(lines, expected, at, same))
                .map(|at| owned(at, replacement))
                .collect(),
        )
    };
    for same in [exact as Same, trim_end] {
        if let Some(found) = alike(same)? {
            return Ok(Some(found));
        }
    }
    let indented = only(
        starts()
            .filter_map(|at| shifted(lines, expected, replacement, at))
            .collect(),
    )?;
    match indented {
        Some(found) => Ok(Some(found)),
        None => alike(punctuation_end),
    }
}

fn mismatch(lines: &[String], expected: &[&str], cursor: usize) -> String {
    let near = expected
        .iter()
        .map(|line| trim(line))
        .find(|line| utf16::len(line) >= 4)
        .and_then(|wanted| lines.iter().position(|line| trim(line) == wanted));
    match near {
        Some(at) if at < cursor => format!(
            " (nearest trimmed match around line {}, possibly overlapping an earlier hunk)",
            at + 1
        ),
        Some(at) => format!(" (nearest trimmed match around line {})", at + 1),
        None => String::new(),
    }
}

/// The number of the first hunk that names no single place: neither its old lines nor its anchor
/// stand in the file only once, so it takes somebody who read the file to tell which is meant.
pub(super) fn ambiguous_hunk(previous: &str, hunks: &[Hunk]) -> Option<usize> {
    let lines: Vec<String> = previous.lines().map(str::to_owned).collect();
    let is_unique = |wanted: &[&str]| {
        let mut places = (0..lines.len()).filter(|&at| fits(&lines, wanted, at, trimmed));
        !wanted.is_empty() && places.next().is_some() && places.next().is_none()
    };
    let named = |hunk: &Hunk| {
        let old = hunk
            .lines
            .iter()
            .filter(|line| line.kind != HunkLineKind::Add);
        let old: Vec<&str> = old.map(|line| line.text.as_str()).collect();
        is_unique(&old)
            || hunk
                .anchor
                .as_deref()
                .is_some_and(|line| is_unique(&[line]))
    };
    let at = hunks.iter().position(|hunk| !named(hunk))?;
    Some(at + 1)
}

/// The text after all hunks of the file `label`, with its line ending and final newline kept.
pub fn apply_hunks(label: &str, previous: &str, hunks: &[Hunk]) -> Result<String, String> {
    let crlf = previous.contains("\r\n");
    let normalized = previous.replace("\r\n", "\n");
    let final_newline = normalized.ends_with('\n');
    let mut lines: Vec<String> = if normalized.is_empty() {
        Vec::new()
    } else {
        let body = normalized.strip_suffix('\n').unwrap_or(&normalized);
        body.split('\n').map(str::to_owned).collect()
    };
    let mut applied = Vec::new();
    let mut cursor = 0;

    for (index, hunk) in hunks.iter().enumerate() {
        let number = index + 1;
        let mut from = cursor;
        if let Some(anchor) = &hunk.anchor {
            let at = find_anchor(&lines, anchor, cursor).ok_or_else(|| {
                format!(
                    "Hunk {number} for {label}: could not find @@ anchor \"{anchor}\" in the current file; read the file again and rebuild the patch"
                )
            })?;
            if hunk.lines.is_empty() {
                cursor = at + 1;
                continue;
            }
            from = at;
        }
        let side = |skipped| {
            hunk.lines
                .iter()
                .filter(|line| line.kind != skipped)
                .map(|line| line.text.as_str())
                .collect::<Vec<_>>()
        };
        let expected = side(HunkLineKind::Add);
        let replacement = side(HunkLineKind::Delete);

        if expected.is_empty() {
            if hunk.anchor.is_none() {
                return Err(format!(
                    "Hunk {number} for {label} has only additions; add context lines"
                ));
            }
            let at = (from + 1).min(lines.len());
            let added = replacement.len();
            lines.splice(at..at, replacement.iter().map(|&line| line.to_owned()));
            record(&mut applied, at, 0, added);
            cursor = at + added;
            continue;
        }

        let mut found = locate(&lines, &expected, &replacement, from, hunk.eof);
        let mut out_of_order = false;
        if found.is_none() && hunk.anchor.is_none() && !hunk.eof && from > 0 {
            found = find_earlier(&lines, &expected, &replacement, from, &applied).map_err(
                |places| {
                    let places: Vec<_> = places
                        .iter()
                        .take(5)
                        .map(|at| (at + 1).to_string())
                        .collect();
                    format!(
                        "Hunk {number} for {label} matches multiple earlier locations (lines {}); add @@ anchor context or order hunks top-to-bottom",
                        places.join(", ")
                    )
                },
            )?;
            out_of_order = found.is_some();
        }
        let Some(Found { at, replacement }) = found else {
            return Err(format!(
                "Hunk {number} for {label} does not match the current file{}; read the file again and rebuild the patch",
                mismatch(&lines, &expected, cursor)
            ));
        };
        let added = replacement.len();
        lines.splice(at..at + expected.len(), replacement);
        record(&mut applied, at, expected.len(), added);
        cursor = if out_of_order {
            (cursor + added)
                .saturating_sub(expected.len())
                .max(at + added)
        } else {
            at + added
        };
    }

    if lines.is_empty() {
        return Ok(String::new());
    }
    let mut body = lines.join("\n");
    if final_newline {
        body.push('\n');
    }
    with_endings(previous, &body, crlf).ok_or_else(|| {
        format!("{label} mixes line endings and is too large to align safely; use smaller edits")
    })
}
