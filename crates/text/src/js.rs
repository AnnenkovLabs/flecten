//! Whitespace as the UI and the files on disk define it: Unicode spaces and the byte order mark, not NEL.

pub(crate) fn is_space(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{FEFF}'
}

pub(crate) fn trim(s: &str) -> &str {
    s.trim_matches(is_space)
}

pub(crate) fn trim_start(s: &str) -> &str {
    s.trim_start_matches(is_space)
}

/// At most the first `max` UTF-16 units.
pub(crate) fn head(text: &str, max: usize) -> &str {
    let mut units = 0;
    let end = text.char_indices().find(|(_, char)| {
        units += char.len_utf16();
        units > max
    });
    end.map_or(text, |(index, _)| &text[..index])
}
