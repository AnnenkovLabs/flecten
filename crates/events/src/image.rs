//! Reading an image file for a model.

use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use fl_base::{Error, Result, fs};

use crate::attachment::max_attachment_bytes;
use crate::media::estimate_media;
use crate::message::ImagePart;

/// Magic bytes, including saved .bin artifacts, determine the image format.
pub fn image_media_type(bytes: &[u8]) -> Option<&'static str> {
    let at = |start: usize, text: &[u8]| bytes.get(start..start + text.len()) == Some(text);
    if at(0, b"\x89PNG\r\n") {
        Some("image/png")
    } else if at(0, b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if at(0, b"GIF87a") || at(0, b"GIF89a") {
        Some("image/gif")
    } else if at(0, b"RIFF") && at(8, b"WEBP") {
        Some("image/webp")
    } else if at(4, b"ftyp") && (at(8, b"avif") || at(8, b"avis")) {
        Some("image/avif")
    } else {
        None
    }
}

/// The Base64 form that `ImagePart::data` holds.
pub fn base64(bytes: &[u8]) -> String {
    STANDARD.encode(bytes)
}

/// Reads and encodes an image of at most 10 MiB. It blocks on the disk.
pub fn read_image(path: &Path) -> Result<ImagePart> {
    let info = path
        .metadata()
        .map_err(|error| Error::file("read", path, error))?;
    if !info.is_file() || info.len() == 0 || info.len() > max_attachment_bytes("image/jpeg") {
        return Err(Error::invalid(
            "Images must be regular files between 1 byte and 10 MiB.",
        ));
    }
    let (bytes, more) = fs::read_start(path, max_attachment_bytes("image/jpeg"))?;
    if more {
        return Err(Error::invalid("Image grew beyond the 10 MiB limit."));
    }
    let media_type = image_media_type(&bytes)
        .ok_or_else(|| Error::invalid("Unsupported image. Use PNG, JPEG, WebP, GIF or AVIF."))?;
    Ok(ImagePart {
        media_type: media_type.to_owned(),
        inline: None,
        path: Some(path.to_string_lossy().into_owned()),
        data: STANDARD.encode(&bytes).into(),
        name: path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned()),
        at_seconds: None,
        estimated_tokens: Some(estimate_media(&bytes, media_type)),
    })
}
