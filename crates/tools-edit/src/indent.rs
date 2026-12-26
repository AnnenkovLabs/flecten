//! A block that differs from the file only by one common change of indentation.

use fl_base::strings::{is_space, trim};
use fl_base::utf16;
use fl_tool_util::split_indent;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Shift<'a> {
    Add(&'a str),
    Remove(&'a str),
    Replace { from: &'a str, to: &'a str },
}

impl Shift<'_> {
    /// The line moved as the file is indented; blank lines stay.
    pub fn apply(&self, line: &str) -> String {
        if trim(line).is_empty() {
            return line.to_owned();
        }
        match self {
            Self::Add(to) => format!("{to}{line}"),
            Self::Remove(from) => line.strip_prefix(from).unwrap_or(line).to_owned(),
            Self::Replace { from, to } => line
                .strip_prefix(from)
                .map_or_else(|| line.to_owned(), |rest| format!("{to}{rest}")),
        }
    }
}

/// The one shift that turns every line of `expected` into that of `actual`, and the length of the
/// longest matched line. `None` when lines differ otherwise or are all blank.
pub(crate) fn uniform_shift<'a>(
    actual: impl Iterator<Item = &'a str>,
    expected: &[&'a str],
) -> Option<(Shift<'a>, usize)> {
    let mut shift = None;
    let mut longest = 0;
    let mut actual = actual.chain(std::iter::repeat(""));
    for &expected in expected {
        let actual = actual.next().unwrap_or("");
        if trim(actual).is_empty() && trim(expected).is_empty() {
            continue;
        }
        let (has, rest) = split_indent(actual);
        let (wanted, wanted_rest) = split_indent(expected);
        let content = rest.trim_end_matches(is_space);
        if content != wanted_rest.trim_end_matches(is_space) {
            return None;
        }
        longest = longest.max(utf16::len(content));
        let current = if let Some(more) = has.strip_prefix(wanted) {
            Shift::Add(more)
        } else if let Some(less) = wanted.strip_prefix(has) {
            Shift::Remove(less)
        } else {
            Shift::Replace {
                from: wanted,
                to: has,
            }
        };
        if shift.as_ref().is_some_and(|shift| *shift != current) {
            return None;
        }
        shift = Some(current);
    }
    shift.map(|shift| (shift, longest))
}
