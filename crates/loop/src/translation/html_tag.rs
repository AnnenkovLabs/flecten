//! Reads one tag, comment or declaration of HTML.

pub(super) struct Tag {
    pub name: String,
    /// Its author asks not to translate what is inside.
    pub is_untranslated: bool,
    pub is_closed: bool,
    /// The place after the `>`.
    pub end: usize,
}

fn position(source: &str, from: usize, found: impl Fn(u8) -> bool) -> usize {
    let rest = source.as_bytes().get(from..).unwrap_or_default();
    let place = rest.iter().position(|byte| found(*byte));
    place.map_or(source.len(), |at| from + at)
}

/// Reads a tag whose name begins at `at`; nothing when the source ends inside it.
pub(super) fn read_tag(source: &str, at: usize) -> Option<Tag> {
    let bytes = source.as_bytes();
    let is_edge = |byte: u8| byte.is_ascii_whitespace() || matches!(byte, b'/' | b'>');
    let mut index = position(source, at, is_edge);
    let mut tag = Tag {
        name: source[at..index].to_ascii_lowercase(),
        is_untranslated: false,
        is_closed: false,
        end: 0,
    };
    loop {
        index = position(source, index, |byte| !byte.is_ascii_whitespace());
        match bytes.get(index)? {
            b'>' => {
                tag.end = index + 1;
                return Some(tag);
            }
            b'/' => {
                tag.is_closed = bytes.get(index + 1) == Some(&b'>');
                index += 1;
                continue;
            }
            _ => {}
        }
        // The first character belongs to the name even when it is `=`.
        let end = position(source, index + 1, |byte| is_edge(byte) || byte == b'=');
        let name = source.get(index..end)?.to_ascii_lowercase();
        index = position(source, end, |byte| !byte.is_ascii_whitespace());
        if bytes.get(index) != Some(&b'=') {
            continue;
        }
        index = position(source, index + 1, |byte| !byte.is_ascii_whitespace());
        let value = match *bytes.get(index)? {
            quote @ (b'"' | b'\'') => {
                let end = position(source, index + 1, |byte| byte == quote);
                let value = source.get(index + 1..end)?;
                index = end + 1;
                value
            }
            _ => {
                let start = index;
                index = position(source, index, |byte| {
                    byte.is_ascii_whitespace() || byte == b'>'
                });
                &source[start..index]
            }
        };
        tag.is_untranslated |= match name.as_str() {
            "translate" => value == "no",
            "class" => value
                .split_ascii_whitespace()
                .any(|class| class == "notranslate"),
            _ => false,
        };
    }
}

/// The place after a comment or a declaration that begins at `at`.
pub(super) fn skip_markup(source: &str, at: usize) -> usize {
    let rest = &source[at..];
    let end = |mark: &str, from: usize| {
        let found = rest.get(from..).and_then(|rest| rest.find(mark));
        found.map(|found| from + found + mark.len())
    };
    let end = if rest.starts_with("<!-->") {
        Some(5)
    } else if rest.starts_with("<!--->") {
        Some(6)
    } else if rest.starts_with("<!--") {
        [end("-->", 4), end("--!>", 4)].into_iter().flatten().min()
    } else {
        end(">", 1)
    };
    at + end.unwrap_or(rest.len())
}
