//! Pictures and sound in the result of a tool. They are checked and stored apart from the text, so
//! they never enter the journal or a log.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use fl_base::{Error, Result};
use fl_events::ImagePart;
use fl_events::attachment::{AttachmentMediaType, MAX_ATTACHMENT_BYTES, MAX_ATTACHMENT_FILES};
use fl_events::media::estimate_media;
use serde_json::Value;

const MAX_BASE64_CHARS: usize = (MAX_ATTACHMENT_BYTES as usize).div_ceil(3) * 4;

/// `type/subtype` in the characters of registered types.
fn is_mime(value: &str) -> bool {
    let Some((kind, sub)) = value.split_once('/') else {
        return false;
    };
    !kind.is_empty()
        && kind.bytes().all(|byte| byte.is_ascii_alphabetic())
        && sub.starts_with(|char: char| char.is_ascii_alphanumeric())
        && sub
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'+' | b'-'))
}

/// The media of a result. A valid type that a chat cannot keep, such as `image/svg+xml`, is left
/// out: the text of the result has a placeholder for it.
pub(crate) fn mcp_media(content: &[Value]) -> Result<Vec<ImagePart>> {
    let blocks: Vec<_> = content
        .iter()
        .filter_map(|block| {
            let kind = block.get("type")?.as_str()?;
            matches!(kind, "image" | "audio").then_some((kind, block))
        })
        .collect();
    if blocks.len() > MAX_ATTACHMENT_FILES {
        return Err(Error::invalid(format!(
            "MCP returned more than {MAX_ATTACHMENT_FILES} media attachments"
        )));
    }
    let parts = blocks.into_iter().map(|(kind, block)| part(kind, block));
    parts.filter_map(Result::transpose).collect()
}

fn part(kind: &str, block: &Value) -> Result<Option<ImagePart>> {
    let text = |key: &str| block.get(key).and_then(Value::as_str).unwrap_or_default();
    let mime = text("mimeType");
    if !is_mime(mime) {
        return Err(Error::invalid("MCP media has an invalid MIME type"));
    }
    let mime = mime.to_ascii_lowercase();
    if mime.split('/').next() != Some(kind) {
        return Err(Error::invalid(
            "MCP media type does not match its MIME type",
        ));
    }
    let broken = || Error::invalid("MCP media is oversized or has invalid base64");
    let data: String = text("data")
        .chars()
        .filter(|char| !matches!(char, ' ' | '\t'..='\r'))
        .collect();
    if data.is_empty() || data.len() > MAX_BASE64_CHARS {
        return Err(broken());
    }
    let bytes = STANDARD.decode(&data).map_err(|_| broken())?;
    if bytes.len() as u64 > MAX_ATTACHMENT_BYTES {
        return Err(broken());
    }
    Ok(AttachmentMediaType::from_name(&mime).map(|_| ImagePart {
        estimated_tokens: Some(estimate_media(&bytes, &mime)),
        media_type: mime,
        inline: None,
        path: None,
        data: data.into(),
        name: None,
    }))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn one(kind: &str, mime: &str, data: &str) -> Result<Vec<ImagePart>> {
        mcp_media(&[json!({"type": kind, "mimeType": mime, "data": data})])
    }

    #[test]
    fn keeps_known_media_without_white_space() {
        let parts = one("image", "Image/PNG", "YW\nJj").unwrap();
        assert_eq!(&*parts[0].data, "YWJj");
        assert_eq!(parts[0].media_type, "image/png");
        assert!(one("image", "image/svg+xml", "YWJj").unwrap().is_empty());
        assert!(one("audio", "audio/mp3", "YWJj").unwrap().is_empty());
        assert!(
            mcp_media(&[json!({"type": "text", "text": "a"}), json!(1)])
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn refuses_broken_and_too_much_media() {
        for (kind, mime, data) in [
            ("image", "image", "YWJj"),
            ("image", "image/", "YWJj"),
            ("image", "image/a/b", "YWJj"),
            ("image", "im4ge/png", "YWJj"),
            ("image", "audio/wav", "YWJj"),
            ("audio", "audio/wav", ""),
            ("image", "image/png", "YWJ"),
            ("image", "image/png", "YWK="),
            ("image", "image/png", "YW-j"),
        ] {
            assert!(one(kind, mime, data).is_err(), "{mime} {data}");
        }
        let block = json!({"type": "image", "mimeType": "image/png", "data": "YWJj"});
        let error = mcp_media(&vec![block; MAX_ATTACHMENT_FILES + 1]).unwrap_err();
        assert_eq!(error.message, "MCP returned more than 5 media attachments");
    }
}
