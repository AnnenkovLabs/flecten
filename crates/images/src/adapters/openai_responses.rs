//! The image tool of the Responses API.

use fl_base::Result;
use reqwest::Response;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::stream::Events;
use super::{data_uri, object};
use crate::context::ImageContext;
use crate::download::{decode_base64, decode_image, each};
use crate::error::invalid;
use crate::frame::frame_size;
use crate::http::{expect, failure_of, send};
use crate::request::{Call, headers};
use crate::types::{GeneratedImage, ImageOutcome, ImageRequest, ImageService, ImageStep};

#[derive(Deserialize)]
struct Item {
    status: Option<String>,
    error: Option<Map<String, Value>>,
    result: Option<String>,
    revised_prompt: Option<String>,
}

/// The picture of a finished output item, when it is the image call.
fn finished(service: &ImageService, payload: &Value) -> Result<Option<GeneratedImage>> {
    let item = payload.get("item").ok_or_else(|| service.unexpected())?;
    let kind = item.get("type").and_then(Value::as_str);
    if kind.ok_or_else(|| service.unexpected())? != "image_generation_call" {
        return Ok(None);
    }
    let item: Item = expect(service, item.clone())?;
    if item.status.as_deref() == Some("failed") || item.error.is_some() {
        return Err(failure_of(service, &json!({ "error": item.error }), None));
    }
    let Some(result) = item.result.filter(|result| !result.is_empty()) else {
        return Ok(None);
    };
    let image = decode_image(&result)?;
    Ok(Some(GeneratedImage {
        revised_prompt: item.revised_prompt,
        ..image
    }))
}

async fn read_stream(
    response: Response,
    context: &ImageContext,
    service: &ImageService,
    index: usize,
) -> Result<GeneratedImage> {
    let mut events = Events::new(response, context, service);
    while let Some((kind, payload)) = events.next().await? {
        match kind.as_str() {
            "response.image_generation_call.in_progress" => {
                context.report(ImageStep::queued(index))
            }
            "response.image_generation_call.generating" => {
                context.report(ImageStep::drawing(index))
            }
            "response.image_generation_call.partial_image" => {
                // A broken draft must not lose the finished picture that follows it.
                if let Some(data) = payload.get("partial_image_b64").and_then(Value::as_str) {
                    let preview = Some(decode_base64(data).into());
                    context.report(ImageStep {
                        preview,
                        ..ImageStep::drawing(index)
                    });
                }
            }
            "response.output_item.done" => {
                if let Some(image) = finished(service, &payload)? {
                    return Ok(image);
                }
            }
            "response.failed" => {
                let response = payload.get("response").filter(|value| value.is_object());
                let response = response.ok_or_else(|| service.unexpected())?;
                return Err(failure_of(service, response, None));
            }
            "error" => return Err(failure_of(service, &payload, None)),
            _ => {}
        }
    }
    Err(service.no_picture())
}

pub(super) async fn run(
    request: &ImageRequest,
    service: &ImageService,
    context: &ImageContext,
) -> Result<ImageOutcome> {
    let Some(chat_model) = &service.chat_model else {
        let name = &service.name;
        return Err(invalid(format!(
            "Set the chat model for {name} in Settings"
        )));
    };
    let mut tool = object(json!({
        "type": "image_generation", "model": request.model, "partial_images": 2,
    }));
    let (ratio, resolution) = (
        request.aspect_ratio.as_deref(),
        request.resolution.as_deref(),
    );
    if ratio.is_some() || resolution.is_some() {
        let (width, height) = frame_size(ratio, resolution, None);
        tool.insert("size".to_owned(), json!(format!("{width}x{height}")));
    }
    if let Some(quality) = &request.quality {
        tool.insert("quality".to_owned(), json!(quality));
    }
    if let Some(background) = &request.background {
        tool.insert("background".to_owned(), json!(background));
    }
    if let Some(mask) = &request.mask {
        tool.insert(
            "input_image_mask".to_owned(),
            json!({ "image_url": data_uri(mask) }),
        );
    }
    tool.extend(request.extra_body.clone().unwrap_or_default());

    let mut content = vec![json!({ "type": "input_text", "text": request.prompt })];
    content.extend(
        request
            .images
            .iter()
            .map(|image| json!({ "type": "input_image", "image_url": data_uri(image) })),
    );
    let body = json!({
        "model": chat_model,
        "stream": true,
        "tool_choice": { "type": "image_generation" },
        "input": [{ "role": "user", "content": content }],
        "tools": [tool],
    });
    let bearer = format!("Bearer {}", service.key());
    let key: &[(&str, &str)] = match service.api_key {
        Some(_) => &[("authorization", &bearer)],
        None => &[],
    };
    let call = Call::json(
        service.url("/responses"),
        headers(key, &service.headers)?,
        &body,
    );
    each(context, request.count, |index| {
        let call = &call;
        async move {
            let response = send(context, service, call).await?;
            read_stream(response, context, service, index).await
        }
    })
    .await
}
