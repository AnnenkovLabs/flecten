//! Forgiving comparison of text a model retyped.

use std::borrow::Cow;

fn plain(char: char) -> Option<char> {
    match char {
        '\u{2018}'..='\u{201b}' => Some('\''),
        '\u{201c}'..='\u{201f}' => Some('"'),
        '\u{2010}'..='\u{2014}' | '\u{2212}' => Some('-'),
        '\u{a0}' | '\u{2007}' | '\u{202f}' => Some(' '),
        _ => None,
    }
}

/// Maps typographic quotes, dashes and non-breaking spaces to plain ASCII.
pub fn normalize_unicode_punctuation(text: &str) -> Cow<'_, str> {
    if !text.chars().any(|char| plain(char).is_some()) {
        return Cow::Borrowed(text);
    }
    Cow::Owned(
        text.chars()
            .map(|char| plain(char).unwrap_or(char))
            .collect(),
    )
}

/// A line split into its leading spaces and tabs and the rest.
pub fn split_indent(line: &str) -> (&str, &str) {
    line.split_at(line.len() - line.trim_start_matches([' ', '\t']).len())
}
