//! Where `oldString` is in a file: exactly, then ever more forgivingly.

use std::borrow::Cow;

use fl_base::strings::is_space;
use fl_tool_util::normalize_unicode_punctuation;

use super::{fuzzy, hint};
use crate::indent::{Shift, uniform_shift};

/// A matched range in bytes and the line ending it uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Match {
    pub start: usize,
    pub end: usize,
    pub crlf: bool,
}

/// How the text was found, from the strictest to the most forgiving.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MatchStrategy {
    Exact,
    Indent,
    TrimEnd,
    Unicode,
    Whitespace,
    Escape,
    TrimmedBoundary,
    BlockAnchor,
    ContextAware,
}

/// What one `oldString` matched and what is to be put there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditMatches<'a> {
    pub matches: Vec<Match>,
    pub new_string: Cow<'a, str>,
    pub strategy: MatchStrategy,
}

/// The lines of a text with where each starts and ends, without its ending.
pub(super) struct Line<'a> {
    pub text: &'a str,
    pub start: usize,
}

pub(super) fn lines(body: &str) -> Vec<Line<'_>> {
    let mut start = 0;
    body.split('\n')
        .map(|raw| {
            let at = start;
            start += raw.len() + 1;
            let ended = start <= body.len();
            let text = match raw.strip_suffix('\r') {
                Some(text) if ended => text,
                _ => raw,
            };
            Line { text, start: at }
        })
        .collect()
}

/// The lines to look for, and whether a line ending has to follow them.
pub(super) fn needle(old: &str) -> (Vec<&str>, bool) {
    let trailing = old.strip_suffix('\n');
    (
        trailing.unwrap_or(old).split('\n').collect(),
        trailing.is_some(),
    )
}

fn is_crlf(body: &str, start: usize, end: usize) -> bool {
    let inside = &body[start..end];
    if inside.contains('\n') {
        return inside.contains("\r\n");
    }
    match body[end..].find('\n') {
        Some(at) => body[..end + at].ends_with('\r'),
        None => body.contains("\r\n"),
    }
}

/// The range of `count` lines from `first`; `None` when the wanted ending does not follow.
pub(super) fn line_range(
    body: &str,
    lines: &[Line<'_>],
    first: usize,
    count: usize,
    trailing: bool,
) -> Option<Match> {
    let start = lines.get(first)?.start;
    let last = lines.get(first + count.checked_sub(1)?)?;
    let mut end = last.start + last.text.len();
    if trailing {
        if body[end..].starts_with("\r\n") {
            end += 2;
        } else if body[end..].starts_with('\n') {
            end += 1;
        } else {
            return None;
        }
    }
    Some(Match {
        start,
        end,
        crlf: is_crlf(body, start, end),
    })
}

/// Blocks of `count` lines that `accept` takes, from the top, not overlapping.
pub(super) fn scan<T>(
    body: &str,
    lines: &[Line<'_>],
    count: usize,
    trailing: bool,
    mut accept: impl FnMut(&[Line<'_>]) -> Option<T>,
) -> Vec<(Match, T)> {
    let mut found = Vec::new();
    let mut at = 0;
    while count > 0 && at + count <= lines.len() {
        if let Some(value) = accept(&lines[at..at + count])
            && let Some(range) = line_range(body, lines, at, count, trailing)
        {
            found.push((range, value));
            at += count;
            continue;
        }
        at += 1;
    }
    found
}

/// Where a match of `needle` from `start` ends, each "\n" also matching "\r\n".
fn match_end(body: &[u8], needle: &[u8], start: usize) -> Option<usize> {
    let mut at = start;
    for &byte in needle {
        if byte == b'\n' && body[at.min(body.len())..].starts_with(b"\r\n") {
            at += 2;
        } else if body.get(at) == Some(&byte) {
            at += 1;
        } else {
            return None;
        }
    }
    Some(at)
}

/// Non-overlapping matches from left to right, the way a global search would find them.
pub(super) fn exact_matches(body: &str, old: &str) -> Vec<Match> {
    let head = old.split('\n').next().unwrap_or(old);
    let mut matches = Vec::new();
    let mut from = 0;
    while !old.is_empty() && from <= body.len() {
        let start = if head.is_empty() {
            body[from..].find('\n').map(|at| {
                let newline = from + at;
                let before_cr = newline > from && body.as_bytes()[newline - 1] == b'\r';
                newline - usize::from(before_cr)
            })
        } else {
            body[from..].find(head).map(|at| from + at)
        };
        let Some(start) = start else { break };
        match match_end(body.as_bytes(), old.as_bytes(), start) {
            Some(end) => {
                matches.push(Match {
                    start,
                    end,
                    crlf: is_crlf(body, start, end),
                });
                from = end;
            }
            None => from = start + body[start..].chars().next().map_or(1, char::len_utf8),
        }
    }
    matches
}

fn trim_end_matches(body: &str, lines: &[Line<'_>], old: &str) -> Vec<Match> {
    let (wanted, trailing) = needle(old);
    let same = |block: &[Line<'_>]| {
        block
            .iter()
            .zip(&wanted)
            .all(|(line, wanted)| {
                line.text.trim_end_matches(is_space) == wanted.trim_end_matches(is_space)
            })
            .then_some(())
    };
    let found = scan(body, lines, wanted.len(), trailing, same);
    found.into_iter().map(|(range, ())| range).collect()
}

/// The replacement text moved to the indentation of the file.
fn reindent(text: &str, shift: &Shift<'_>) -> String {
    let (lines, trailing) = needle(text);
    let moved: Vec<_> = lines.iter().map(|line| shift.apply(line)).collect();
    moved.join("\n") + if trailing { "\n" } else { "" }
}

fn indent_matches<'a>(
    body: &str,
    lines: &[Line<'_>],
    old: &str,
    new: &'a str,
) -> (Vec<Match>, Cow<'a, str>) {
    let (wanted, trailing) = needle(old);
    let found = scan(body, lines, wanted.len(), trailing, |block| {
        let actual = block.iter().map(|line| line.text);
        // Short lines such as a lone brace look alike at any depth.
        uniform_shift(actual, &wanted)
            .filter(|(_, longest)| *longest >= 4)
            .map(|(shift, _)| reindent(new, &shift))
    });
    match <[(Match, String); 1]>::try_from(found) {
        Ok([(range, moved)]) => (vec![range], Cow::Owned(moved)),
        Err(many) => (
            many.into_iter().map(|(range, _)| range).collect(),
            Cow::Borrowed(new),
        ),
    }
}

/// Matches in the text with plain punctuation, as ranges of `body`.
fn unicode_matches(body: &str, old: &str) -> Vec<Match> {
    let plain_body = normalize_unicode_punctuation(body);
    let plain_old = normalize_unicode_punctuation(old);
    if matches!(plain_body, Cow::Borrowed(_)) && matches!(plain_old, Cow::Borrowed(_)) {
        return Vec::new();
    }
    // One character stays one character, so positions correspond by character.
    let places: Vec<(usize, usize)> = plain_body
        .char_indices()
        .map(|(at, _)| at)
        .chain([plain_body.len()])
        .zip(body.char_indices().map(|(at, _)| at).chain([body.len()]))
        .collect();
    let real = |plain: usize| {
        let index = places.binary_search_by_key(&plain, |place| place.0).ok()?;
        Some(places[index].1)
    };
    exact_matches(&plain_body, &plain_old)
        .into_iter()
        .filter_map(|found| {
            Some(Match {
                start: real(found.start)?,
                end: real(found.end)?,
                ..found
            })
        })
        .collect()
}

/// Finds `old` in `body`: exactly, then with trailing spaces, indentation, typographic
/// punctuation, spacing, escapes, blank edges and anchor lines forgiven. Several matches at one
/// stage are all returned, so an ambiguity is never settled by a looser stage.
pub fn find_edit_matches<'a>(
    body: &str,
    old: &str,
    new: &'a str,
    replace_all: bool,
) -> EditMatches<'a> {
    let found = |matches, strategy| EditMatches {
        matches,
        new_string: Cow::Borrowed(new),
        strategy,
    };
    let exact = exact_matches(body, old);
    if !exact.is_empty() || old.is_empty() || hint::has_line_numbers(body, old) {
        return found(exact, MatchStrategy::Exact);
    }
    let lines = lines(body);
    let trimmed = trim_end_matches(body, &lines, old);
    if !trimmed.is_empty() {
        return found(trimmed, MatchStrategy::TrimEnd);
    }
    if !replace_all {
        let (matches, new_string) = indent_matches(body, &lines, old, new);
        if !matches.is_empty() {
            return EditMatches {
                matches,
                new_string,
                strategy: MatchStrategy::Indent,
            };
        }
    }
    let unicode = unicode_matches(body, old);
    if !unicode.is_empty() {
        return found(unicode, MatchStrategy::Unicode);
    }
    let Some((matches, strategy)) = fuzzy::find(body, &lines, old, replace_all) else {
        return found(Vec::new(), MatchStrategy::Exact);
    };
    // An `oldString` escaped once too often comes with a `newString` escaped the same way.
    let plain = fuzzy::unescape(old);
    let over_escaped = strategy == MatchStrategy::Escape
        && plain != old
        && !exact_matches(body, &plain).is_empty();
    let mut result = found(matches, strategy);
    if over_escaped {
        result.new_string = Cow::Owned(fuzzy::unescape(new));
    }
    result
}
