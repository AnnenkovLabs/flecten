//! Chat completions that answer with pictures.

use fl_base::Result;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{data_uri, ignored, object, with_extra};
use crate::context::ImageContext;
use crate::download::{download, each};
use crate::error::moderation;
use crate::http::{call_json, expect};
use crate::request::{Call, headers};
use crate::types::{GeneratedImage, ImageOutcome, ImageRequest, ImageService};

#[derive(Deserialize)]
struct Answer {
    choices: Vec<Choice>,
}

#[derive(Deserialize)]
struct Choice {
    message: Option<Message>,
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
struct Message {
    images: Option<Vec<Picture>>,
    refusal: Option<String>,
}

#[derive(Deserialize)]
struct Picture {
    image_url: Link,
}

#[derive(Deserialize)]
struct Link {
    url: String,
}

async fn picture(
    context: &ImageContext,
    service: &ImageService,
    call: &Call,
) -> Result<GeneratedImage> {
    let answer: Answer = expect(service, call_json(context, service, call).await?)?;
    let choice = answer.choices.into_iter().next();
    let finish = choice
        .as_ref()
        .and_then(|choice| choice.finish_reason.clone());
    let message = choice.and_then(|choice| choice.message);
    let (images, refusal) = message.map_or((None, None), |m| (m.images, m.refusal));
    let link = images.and_then(|images| images.into_iter().next());
    if let Some(link) = link.filter(|link| !link.image_url.url.is_empty()) {
        return download(context, service, &link.image_url.url).await;
    }
    let refusal = refusal.filter(|refusal| !refusal.is_empty());
    if refusal.is_some() || finish.as_deref() == Some("content_filter") {
        return Err(moderation(
            refusal.unwrap_or_else(|| "content_filter".to_owned()),
        ));
    }
    Err(service.no_picture())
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
    let mut content = vec![json!({ "type": "text", "text": request.prompt })];
    content.extend(
        request
            .images
            .iter()
            .map(|image| json!({ "type": "image_url", "image_url": { "url": data_uri(image) } })),
    );
    let mut body = object(json!({
        "model": request.model,
        "modalities": ["image", "text"],
        "messages": [{ "role": "user", "content": content }],
    }));
    let mut config = serde_json::Map::new();
    if let Some(ratio) = &request.aspect_ratio {
        config.insert("aspect_ratio".to_owned(), json!(ratio));
    }
    if let Some(resolution) = &request.resolution {
        config.insert("image_size".to_owned(), json!(resolution));
    }
    if !config.is_empty() {
        body.insert("image_config".to_owned(), Value::Object(config));
    }
    let bearer = format!("Bearer {}", service.key());
    let key: &[(&str, &str)] = match service.api_key {
        Some(_) => &[("authorization", &bearer)],
        None => &[],
    };
    let call = Call::json(
        service.url("/chat/completions"),
        headers(key, &service.headers)?,
        &with_extra(body, request),
    );
    let mut outcome = each(context, request.count, |_| picture(context, service, &call)).await?;
    outcome.notes.splice(0..0, notes);
    Ok(outcome)
}
