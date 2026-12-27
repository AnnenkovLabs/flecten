//! Room that images, documents and recordings take in the context, before a provider reports it.

use crate::audio;
use crate::message::ImagePart;

/// Local estimates reserve context before provider usage is available. Billing uses provider usage.
pub fn media_tokens(part: &ImagePart) -> u64 {
    let length = part.data.len() as u64;
    match part.estimated_tokens {
        Some(tokens) => tokens,
        None if part.media_type == "application/pdf" => length.div_ceil(4).max(4096),
        None if part.media_type.starts_with("audio/") => (length * 3).div_ceil(1600).max(1),
        None => 1024,
    }
}

fn u16_be(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from(u16::from_be_bytes(
        bytes.get(at..at + 2)?.try_into().ok()?,
    )))
}

/// Where the `%PDF-` header starts within the first 1024 bytes, which ISO 32000-1 allows.
pub fn pdf_header_offset(bytes: &[u8]) -> Option<usize> {
    let head = &bytes[..bytes.len().min(1024)];
    head.windows(5).position(|window| window == b"%PDF-")
}

/// Whether a file is a PDF, from its name and first bytes. A text that only mentions `%PDF-` is none.
pub fn is_pdf(path: &str, sample: &[u8]) -> bool {
    match pdf_header_offset(sample) {
        None => false,
        Some(0) => true,
        Some(_) => path.to_lowercase().ends_with(".pdf") || !is_text(sample),
    }
}

/// UTF-8 without zero bytes; the last character may be cut.
fn is_text(sample: &[u8]) -> bool {
    !sample.contains(&0)
        && std::str::from_utf8(sample).map_or_else(|error| error.error_len().is_none(), |_| true)
}

/// Width and height from the header of a PNG, GIF or JPEG.
pub fn image_dimensions(bytes: &[u8], media_type: &str) -> Option<(u32, u32)> {
    match media_type {
        "image/png" if bytes.starts_with(b"\x89PNG") => {
            let side =
                |at: usize| Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
            Some((side(16)?, side(20)?))
        }
        "image/gif" if bytes.starts_with(b"GIF") => {
            let side = |at: usize| {
                Some(u32::from(u16::from_le_bytes(
                    bytes.get(at..at + 2)?.try_into().ok()?,
                )))
            };
            Some((side(6)?, side(8)?))
        }
        "image/jpeg" if bytes.starts_with(&[0xff, 0xd8]) => jpeg_dimensions(bytes),
        _ => None,
    }
}

fn jpeg_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut offset = 2;
    loop {
        let (start, marker) = (*bytes.get(offset)?, *bytes.get(offset + 1)?);
        if start != 0xff {
            return None;
        }
        match marker {
            // Any number of fill bytes may stand before a marker.
            0xff => {
                offset += 1;
                continue;
            }
            0xd9 | 0xda => return None,
            _ => {}
        }
        let size = u16_be(bytes, offset + 2)?;
        let next = offset + 2 + size as usize;
        if size < 2 || next > bytes.len() {
            return None;
        }
        let frame = matches!(marker, 0xc0..=0xcf) && !matches!(marker, 0xc4 | 0xc8 | 0xcc);
        if frame && size >= 7 {
            return Some((u16_be(bytes, offset + 7)?, u16_be(bytes, offset + 5)?));
        }
        offset = next;
    }
}

/// Tokens to reserve for a file of this type.
pub fn estimate_media(bytes: &[u8], media_type: &str) -> u64 {
    let length = bytes.len() as u64;
    if media_type == "application/pdf" {
        // ponytail: a byte reserve that also covers compressed page streams, until a provider's
        // token counting endpoint is used.
        return length.div_ceil(3).max(4096);
    }
    if media_type.starts_with("audio/") {
        // ponytail: other containers reserve as if they had 32 kbps, until a reader for them exists.
        return match audio::duration(bytes, media_type) {
            Some(seconds) => (seconds * 10.0).ceil() as u64,
            None => length.div_ceil(400).max(1),
        };
    }
    match image_dimensions(bytes, media_type) {
        Some((width, height)) if width > 0 && height > 0 => {
            let scale = (2048.0 / f64::from(width.max(height))).min(1.0);
            let tiles = |side: u32| (f64::from(side) * scale / 512.0).ceil() as u64;
            85 + 170 * tiles(width) * tiles(height)
        }
        _ => 2048,
    }
}

pub fn recording_type(path: &std::path::Path) -> Option<&'static str> {
    Some(
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "mp4" | "m4v" => "video/mp4",
            "mov" => "video/quicktime",
            "webm" => "video/webm",
            "mkv" => "video/x-matroska",
            "avi" => "video/x-msvideo",
            "mp3" => "audio/mpeg",
            "wav" => "audio/wav",
            "flac" => "audio/flac",
            "ogg" | "opus" | "oga" => "audio/ogg",
            "m4a" => "audio/mp4",
            "aac" => "audio/aac",
            _ => return None,
        },
    )
}
