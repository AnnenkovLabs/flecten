//! Images, documents and recordings in the words of each protocol.

use fl_base::error::codes;
use fl_base::{Error, Result};
use fl_events::inline_images::{ContentPart, user_content_parts};
use fl_events::message::{ImagePart, UserMessage};
use serde_json::{Value, json};

const PDF: &str = "application/pdf";

/// The parts of a user message in their order.
pub(crate) fn user_parts(
    message: &UserMessage,
    text: impl Fn(String) -> Value,
    media: impl Fn(&ImagePart) -> Result<Value>,
) -> Result<Vec<Value>> {
    user_content_parts(message)
        .into_iter()
        .map(|part| match part {
            ContentPart::Text(content) => Ok(text(content)),
            ContentPart::Media { image, .. } => media(image),
        })
        .collect()
}

/// Not an invalid request, which would keep a fallback model that takes the attachment from it.
fn refused(message: impl Into<String>) -> Error {
    Error::new(codes::PROVIDER_FAILED, message)
}

fn is_audio(part: &ImagePart) -> bool {
    part.media_type.starts_with("audio/")
}

pub(crate) fn data_url(part: &ImagePart) -> String {
    format!("data:{};base64,{}", part.media_type, part.data)
}

fn file_name(part: &ImagePart) -> &str {
    part.name.as_deref().unwrap_or("attachment.pdf")
}

pub(crate) fn chat_media(part: &ImagePart) -> Result<Value> {
    if is_audio(part) {
        let format = match part.media_type.as_str() {
            "audio/wav" => "wav",
            "audio/mpeg" => "mp3",
            _ => {
                return Err(refused(format!(
                    "Chat audio input accepts WAV or MP3. Convert {} before attaching it.",
                    part.name.as_deref().unwrap_or(&part.media_type)
                )));
            }
        };
        let audio = json!({ "data": &*part.data, "format": format });
        return Ok(json!({ "type": "input_audio", "input_audio": audio }));
    }
    if part.media_type == PDF {
        let file = json!({ "filename": file_name(part), "file_data": data_url(part) });
        return Ok(json!({ "type": "file", "file": file }));
    }
    Ok(json!({ "type": "image_url", "image_url": { "url": data_url(part) } }))
}

pub(crate) fn responses_media(part: &ImagePart) -> Result<Value> {
    if is_audio(part) {
        if matches!(
            part.media_type.as_str(),
            "audio/wav" | "audio/mpeg" | "audio/mp4" | "audio/webm" | "audio/ogg"
        ) {
            return Ok(json!({"type":"input_audio","audio_url":data_url(part)}));
        }
        return Err(refused(
            "This connection accepts WAV, MP3, M4A, WebM or OGG audio.",
        ));
    }
    if part.media_type == PDF {
        return Ok(json!({
            "type": "input_file",
            "filename": file_name(part),
            "file_data": data_url(part),
        }));
    }
    Ok(json!({ "type": "input_image", "image_url": data_url(part) }))
}

pub(crate) fn anthropic_media(part: &ImagePart) -> Result<Value> {
    if is_audio(part) {
        return Err(refused(
            "Anthropic does not accept audio input. Select an audio model before attaching audio.",
        ));
    }
    if part.media_type == "image/avif" {
        return Err(refused(format!(
            "Anthropic does not accept AVIF images ({}). Convert it to PNG, JPEG, WebP, or GIF before attaching.",
            part.name.as_deref().unwrap_or("image")
        )));
    }
    let kind = if part.media_type == PDF {
        "document"
    } else {
        "image"
    };
    let source = json!({ "type": "base64", "media_type": part.media_type, "data": &*part.data });
    Ok(json!({ "type": kind, "source": source }))
}

pub(crate) fn gemini_media(part: &ImagePart) -> Result<Value> {
    Ok(json!({ "inlineData": { "mimeType": part.media_type, "data": &*part.data } }))
}
