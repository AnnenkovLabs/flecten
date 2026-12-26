//! Gemini `generateContent`.

use fl_base::{Result, utf16};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{base64, ignored, object, with_extra};
use crate::context::ImageContext;
use crate::download::{decode_image, each};
use crate::error::{empty, moderation};
use crate::http::{call_json, expect};
use crate::request::{Call, encode_component, headers};
use crate::types::{GeneratedImage, ImageOutcome, ImageRequest, ImageService};

const REFUSALS: [&str; 7] = [
    "SAFETY",
    "IMAGE_SAFETY",
    "PROHIBITED_CONTENT",
    "IMAGE_PROHIBITED_CONTENT",
    "BLOCKLIST",
    "IMAGE_RECITATION",
    "RECITATION",
];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Answer {
    #[serde(default)]
    candidates: Vec<Candidate>,
    prompt_feedback: Option<Feedback>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Feedback {
    block_reason: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Candidate {
    finish_reason: Option<String>,
    content: Option<Content>,
}

#[derive(Deserialize)]
struct Content {
    #[serde(default)]
    parts: Vec<Part>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Part {
    inline_data: Option<Inline>,
    thought: Option<bool>,
    text: Option<String>,
}

#[derive(Deserialize)]
struct Inline {
    data: String,
}

async fn picture(
    context: &ImageContext,
    service: &ImageService,
    call: &Call,
) -> Result<GeneratedImage> {
    let answer: Answer = expect(service, call_json(context, service, call).await?)?;
    let refused =
        |reason: &str| moderation(format!("{} refused the request ({reason})", service.name));
    let block = answer
        .prompt_feedback
        .and_then(|feedback| feedback.block_reason);
    if let Some(reason) = block.filter(|reason| !reason.is_empty()) {
        return Err(refused(&reason));
    }
    let parts: Vec<&Part> = answer
        .candidates
        .iter()
        .filter_map(|candidate| candidate.content.as_ref())
        .flat_map(|content| &content.parts)
        .collect();
    let drawn = parts
        .iter()
        .rev()
        .filter(|part| part.thought != Some(true))
        .find_map(|part| part.inline_data.as_ref());
    if let Some(inline) = drawn {
        return decode_image(&inline.data);
    }
    let reason = answer
        .candidates
        .iter()
        .filter_map(|candidate| candidate.finish_reason.as_deref())
        .find(|reason| REFUSALS.contains(reason));
    if let Some(reason) = reason {
        return Err(refused(reason));
    }
    let words: Vec<&str> = parts
        .iter()
        .filter_map(|part| part.text.as_deref())
        .filter(|text| !text.is_empty())
        .collect();
    let words = words.join(" ");
    let explanation = utf16::head(&words, 300);
    let colon = if explanation.is_empty() { "" } else { ": " };
    Err(empty(format!(
        "{} returned no picture{colon}{explanation}",
        service.name
    )))
}

pub(super) async fn run(
    request: &ImageRequest,
    service: &ImageService,
    context: &ImageContext,
) -> Result<ImageOutcome> {
    if request.mask.is_some() {
        return Err(service.refuses("does not accept a mask"));
    }
    let notes = ignored(
        service,
        &[
            ("quality", &request.quality),
            ("background", &request.background),
        ],
    );
    let mut parts = vec![json!({ "text": request.prompt })];
    parts.extend(request.images.iter().map(
        |image| json!({ "inlineData": { "mimeType": image.media_type, "data": base64(image) } }),
    ));
    let mut generation = object(json!({ "responseModalities": ["TEXT", "IMAGE"] }));
    let mut config = serde_json::Map::new();
    if let Some(ratio) = &request.aspect_ratio {
        config.insert("aspectRatio".to_owned(), json!(ratio));
    }
    if let Some(resolution) = &request.resolution {
        config.insert("imageSize".to_owned(), json!(resolution));
    }
    if !config.is_empty() {
        generation.insert("imageConfig".to_owned(), Value::Object(config));
    }
    let body = object(json!({
        "contents": [{ "role": "user", "parts": parts }],
        "generationConfig": generation,
    }));
    let model = encode_component(&request.model);
    let key: &[(&str, &str)] = match &service.api_key {
        Some(key) => &[("x-goog-api-key", key)],
        None => &[],
    };
    let call = Call::json(
        service.url(&format!("/models/{model}:generateContent")),
        headers(key, &service.headers)?,
        &with_extra(body, request),
    );
    let mut outcome = each(context, request.count, |_| picture(context, service, &call)).await?;
    outcome.notes.splice(0..0, notes);
    Ok(outcome)
}
