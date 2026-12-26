//! The text of a body in the encoding the server or the page names.

use encoding_rs::{Encoding, UTF_8};

use crate::html::{Scanner, Token};

/// A byte order mark wins, then the header, then a `meta` tag near the start, then UTF-8.
pub(crate) fn decode(bytes: &[u8], content_type: &str) -> String {
    let encoding = charset_of(content_type)
        .and_then(|label| Encoding::for_label(label.as_bytes()))
        .or_else(|| meta_charset(bytes))
        .unwrap_or(UTF_8);
    encoding.decode(bytes).0.into_owned()
}

fn charset_of(content_type: &str) -> Option<String> {
    content_type.split(';').find_map(|part| {
        let (name, value) = part.split_once('=')?;
        let named = name.trim().eq_ignore_ascii_case("charset");
        named.then(|| value.trim().trim_matches(['"', '\'']).to_owned())
    })
}

fn meta_charset(bytes: &[u8]) -> Option<&'static Encoding> {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(2048)]);
    let found = Scanner::new(&head).find_map(|token| {
        let Token::Tag(tag) = token else {
            return None;
        };
        if tag.name != "meta" {
            return None;
        }
        let label = tag
            .attribute("charset")
            .or_else(|| charset_of(&tag.attribute("content")?))?;
        Encoding::for_label(label.as_bytes())
    })?;
    // A page whose `meta` tag reads as ASCII cannot be UTF-16.
    Some(if found.name().starts_with("UTF-16") {
        UTF_8
    } else {
        found
    })
}
