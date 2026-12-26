//! Lengths and offsets in UTF-16 code units, the unit of the wire, the budgets and the hashes.

/// The number of UTF-16 units in `text`.
pub fn len(text: &str) -> usize {
    len_bytes(text.as_bytes())
}

/// `len` of UTF-8 that may begin or end inside a character: such a character counts where it starts.
pub fn len_bytes(text: &[u8]) -> usize {
    // Every character starts with one byte that is not a continuation byte; a character of four
    // bytes is a pair of units.
    text.iter()
        .map(|byte| usize::from(byte & 0xc0 != 0x80) + usize::from(*byte >= 0xf0))
        .sum()
}

/// The byte index `units` into `text`: the start of the character that holds that unit, or the end.
pub fn byte_index(text: &str, units: usize) -> usize {
    if text.is_ascii() {
        return units.min(text.len());
    }
    let mut seen = 0;
    for (index, char) in text.char_indices() {
        seen += char.len_utf16();
        if seen > units {
            return index;
        }
    }
    text.len()
}

/// The units before the byte `index`, which must be a character boundary.
pub fn units_before(text: &str, index: usize) -> usize {
    len(&text[..index])
}

/// The units from `start` up to `end`, both limited to the text. A pair that a limit would split
/// belongs to the part after it.
pub fn slice(text: &str, start: usize, end: usize) -> &str {
    if start >= end {
        return "";
    }
    let from = byte_index(text, start);
    &text[from..from.max(byte_index(text, end))]
}

/// At most the first `max` units.
pub fn head(text: &str, max: usize) -> &str {
    &text[..byte_index(text, max)]
}

/// At most the last `max` units.
pub fn tail(text: &str, max: usize) -> &str {
    let mut left = max;
    for (index, char) in text.char_indices().rev() {
        match left.checked_sub(char.len_utf16()) {
            Some(rest) => left = rest,
            None => return &text[index + char.len_utf8()..],
        }
    }
    text
}
