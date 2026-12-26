//! The OpenAI Images API and the services that copy it.

use fl_base::Result;
use fl_proto::image_generation::{DialectFeature, DialectInputs};
use reqwest::Response;
use reqwest::header::CONTENT_TYPE;
use serde::Deserialize;
use serde_json::{Map, Value};

use super::openai_fields::{edit_form, fields};
use super::stream::Events;
use super::with_extra;
use crate::context::ImageContext;
use crate::download::{decode_base64, decode_image, download, each};
use crate::error::moderation;
use crate::http::{expect, failure_of, read_json, send, service_error};
use crate::request::{Call, encode_component, headers};
use crate::types::{GeneratedImage, ImageOutcome, ImageRequest, ImageService, ImageStep};

#[derive(Deserialize)]
struct Picture {
    b64_json: Option<String>,
    url: Option<String>,
    revised_prompt: Option<String>,
    respect_moderation: Option<bool>,
    error: Option<Map<String, Value>>,
}

#[derive(Deserialize)]
struct Answer {
    data: Vec<Value>,
}

async fn read_picture(
    context: &ImageContext,
    service: &ImageService,
    item: Picture,
) -> Result<Option<GeneratedImage>> {
    let image = match (item.b64_json, item.url) {
        (Some(data), _) if !data.is_empty() => Some(decode_image(&data)?),
        (_, Some(url)) if !url.is_empty() => Some(download(context, service, &url).await?),
        _ => None,
    };
    Ok(image.map(|image| GeneratedImage {
        revised_prompt: item.revised_prompt,
        ..image
    }))
}

async fn read_images(
    response: Response,
    context: &ImageContext,
    service: &ImageService,
) -> Result<(Vec<GeneratedImage>, Vec<String>)> {
    let answer: Answer = expect(service, read_json(context, service, response).await?)?;
    let mut images = Vec::new();
    let mut refusals = Vec::new();
    for value in answer.data {
        let item: Picture = expect(service, value.clone())?;
        if item.respect_moderation == Some(false) || item.error.is_some() {
            refusals.push(value);
        } else if let Some(image) = read_picture(context, service, item).await? {
            images.push(image);
        }
    }
    let refused = format!("One picture was refused by {}.", service.name);
    if images.is_empty() {
        let Some(refusal) = refusals.first() else {
            return Err(service.no_picture());
        };
        let (code, message) = service_error(refusal);
        return Err(moderation(message.or(code).map_or(refused, str::to_owned)));
    }
    Ok((images, vec![refused; refusals.len()]))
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
            "image_generation.partial_image" | "image_edit.partial_image" => {
                // A broken draft must not lose the finished picture that follows it.
                if let Some(data) = payload.get("b64_json").and_then(Value::as_str) {
                    let preview = Some(decode_base64(data).into());
                    context.report(ImageStep {
                        preview,
                        ..ImageStep::drawing(index)
                    });
                }
            }
            "image_generation.completed" | "image_edit.completed" => {
                let item = expect(service, payload)?;
                if let Some(image) = read_picture(context, service, item).await? {
                    return Ok(image);
                }
            }
            "error" => {
                if !payload.get("error").is_some_and(Value::is_object) {
                    return Err(service.unexpected());
                }
                return Err(failure_of(service, &payload, None));
            }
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
    let dialect = &service.dialect;
    let has_images = !request.images.is_empty();
    if request.mask.is_some() {
        let can_mask = dialect.supports.contains(&DialectFeature::Mask);
        if !can_mask || dialect.inputs != DialectInputs::Multipart {
            return Err(service.refuses("does not accept a mask"));
        }
        if !has_images {
            return Err(service.refuses("requires input images with a mask"));
        }
    }

    let multipart = has_images && dialect.inputs == DialectInputs::Multipart;
    let editing = multipart || (has_images && dialect.inputs == DialectInputs::Json);
    let operation = if editing { "edits" } else { "generations" };
    let url = if dialect.azure {
        let deployment = encode_component(&request.model);
        service.url(&format!(
            "/openai/deployments/{deployment}/images/{operation}?api-version=2025-04-01-preview"
        ))
    } else if editing {
        service.url("/images/edits")
    } else {
        service.url(dialect.path.unwrap_or("/images/generations"))
    };
    let bearer = format!("Bearer {}", service.key());
    let key = match &service.api_key {
        Some(key) if dialect.azure => vec![("api-key", key.as_str())],
        Some(_) => vec![("authorization", bearer.as_str())],
        None => Vec::new(),
    };
    let headers = headers(&key, &service.headers)?;

    let mut notes = Vec::new();
    let batch = !dialect.stream && dialect.batch;
    let fields = fields(request, service, batch, &mut notes);
    let call = if multipart {
        Call::form(url, headers, edit_form(&fields, request))
    } else {
        Call::json(url, headers, &with_extra(fields, request))
    };

    if batch {
        let response = send(context, service, &call).await?;
        let (images, refused) = read_images(response, context, service).await?;
        notes.extend(refused);
        return Ok(ImageOutcome { images, notes });
    }

    let refused = std::sync::Mutex::new(Vec::new());
    let mut outcome = each(context, request.count, |index| {
        let (call, refused) = (&call, &refused);
        async move {
            let response = send(context, service, call).await?;
            let media_type = response
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.split(';').next())
                .map(|value| value.trim().to_ascii_lowercase());
            if dialect.stream && media_type.as_deref() == Some("text/event-stream") {
                return read_stream(response, context, service, index).await;
            }
            let (images, extra) = read_images(response, context, service).await?;
            refused
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .extend(extra);
            images
                .into_iter()
                .next()
                .ok_or_else(|| service.no_picture())
        }
    })
    .await?;
    notes.extend(
        refused
            .into_inner()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
    );
    notes.append(&mut outcome.notes);
    outcome.notes = notes;
    Ok(outcome)
}
