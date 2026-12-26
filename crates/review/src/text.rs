//! String helpers for review data.

use std::collections::HashSet;

use fl_base::utf16;

const SPACE: [char; 6] = [' ', '\t', '\r', '\n', '\u{c}', '\u{b}'];

/// Collapses every run of white space to one space and trims, so quotes compare by content.
pub(crate) fn squash(text: &str) -> String {
    text.split(SPACE)
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Lower-cased words longer than two characters, for a cheap similarity of two findings.
pub(crate) fn word_set(text: &str) -> HashSet<String> {
    let lower = text.to_lowercase();
    lower
        .split(|c: char| {
            !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c > '\u{7f}')
        })
        .filter(|word| utf16::len(word) > 2)
        .map(str::to_owned)
        .collect()
}

/// Jaccard similarity of two word sets, from 0 to 1.
pub(crate) fn similarity(left: &HashSet<String>, right: &HashSet<String>) -> f64 {
    if left.is_empty() || right.is_empty() {
        return 0.0;
    }
    let shared = left.intersection(right).count();
    shared as f64 / (left.len() + right.len() - shared) as f64
}

/// Cuts a text to `limit` characters and says so.
pub(crate) fn clip(text: &str, limit: usize) -> String {
    let length = utf16::len(text);
    if length <= limit {
        return text.to_owned();
    }
    format!(
        "{}\n[truncated: {} more characters]",
        utf16::head(text, limit),
        length - limit
    )
}

/// Lines without terminators; a final newline does not add an empty line.
pub(crate) fn split_lines(text: &str) -> Vec<String> {
    let mut lines: Vec<&str> = text.split('\n').collect();
    if lines.last() == Some(&"") {
        lines.pop();
    }
    lines
        .into_iter()
        .map(|line| line.strip_suffix('\r').unwrap_or(line).to_owned())
        .collect()
}

/// A short field a model wrote: redacted, trimmed and cut without a marker.
pub(crate) fn field(value: Option<&str>, limit: usize) -> String {
    let clean = fl_base::redact::redact(fl_base::strings::trim(value.unwrap_or_default()));
    utf16::head(&clean, limit).to_owned()
}

/// Redacts a text after cutting it with a marker.
pub(crate) fn clip_redacted(text: &str, limit: usize) -> String {
    fl_base::redact::redact(&clip(text, limit)).into_owned()
}
