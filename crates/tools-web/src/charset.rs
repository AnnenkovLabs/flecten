//! The text of a body in the encoding the server or the page names.

use encoding_rs::{Encoding, UTF_8};

use crate::html::{Token, tokens};

/// A byte order mark wins, then the header, then the XML declaration or, in HTML, a `meta` tag
/// near the start, then UTF-8.
pub(crate) fn decode(bytes: &[u8], content_type: &str) -> String {
    let encoding = charset_of(content_type)
        .and_then(|label| Encoding::for_label(label.as_bytes()))
        .or_else(|| declared_charset(bytes, content_type))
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

fn declared_charset(bytes: &[u8], content_type: &str) -> Option<&'static Encoding> {
    // ponytail: a name given after the first 64 KiB is not seen; read further if a page needs it.
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(64 * 1024)]);
    let label = |label: &str| Encoding::for_label(label.as_bytes());
    // Other text may only quote a `meta` tag.
    let kind = content_type.to_ascii_lowercase();
    let html = kind.is_empty() || kind.contains("html");
    let found = xml_declaration(&head).and_then(label).or_else(|| {
        if !html {
            return None;
        }
        tokens(&head).iter().find_map(|token| {
            let Token::Tag(tag) = token else {
                return None;
            };
            if tag.name != "meta" {
                return None;
            }
            match tag.attribute("charset") {
                Some(charset) => label(charset),
                None => label(&charset_of(tag.attribute("content")?)?),
            }
        })
    })?;
    // A page whose declaration reads as ASCII cannot be UTF-16.
    Some(if found.name().starts_with("UTF-16") {
        UTF_8
    } else {
        found
    })
}

/// The `encoding` of `<?xml version="1.0" encoding="..."?>`.
fn xml_declaration(head: &str) -> Option<&str> {
    let declaration = head.strip_prefix("<?xml")?.split("?>").next()?;
    let (_, after) = declaration.split_once("encoding")?;
    let after = after.trim_start().strip_prefix('=')?.trim_start();
    let quote = after.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    after[1..].split(quote).next()
}
