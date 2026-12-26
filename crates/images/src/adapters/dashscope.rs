//! Alibaba DashScope multimodal generation.

use fl_base::Result;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{data_uri, ignored, object, with_extra};
use crate::context::ImageContext;
use crate::download::download_all;
use crate::error::moderation;
use crate::frame::frame_size;
use crate::http::{call_json, expect, failure_of};
use crate::request::{Call, headers};
use crate::types::{ImageOutcome, ImageRequest, ImageService, ImageStep};

#[derive(Deserialize)]
struct Answer {
    code: Option<String>,
    output: Option<Output>,
}

#[derive(Deserialize)]
struct Output {
    choices: Vec<Choice>,
}

#[derive(Deserialize)]
struct Choice {
    message: Message,
}

#[derive(Deserialize)]
struct Message {
    content: Vec<Content>,
}

#[derive(Deserialize)]
struct Content {
    image: Option<String>,
}

fn body(request: &ImageRequest) -> Value {
    let mut parameters = object(json!({ "n": request.count, "watermark": false }));
    let (ratio, resolution) = (
        request.aspect_ratio.as_deref(),
        request.resolution.as_deref(),
    );
    if ratio.is_some() || resolution.is_some() {
        let (width, height) = frame_size(ratio, resolution, None);
        parameters.insert("size".to_owned(), json!(format!("{width}*{height}")));
    }
    let mut content: Vec<Value> = request
        .images
        .iter()
        .map(|image| json!({ "image": data_uri(image) }))
        .collect();
    content.push(json!({ "text": request.prompt }));
    json!({
        "model": request.model,
        "input": { "messages": [{ "role": "user", "content": content }] },
        "parameters": with_extra(parameters, request),
    })
}

pub(super) async fn run(
    request: &ImageRequest,
    service: &ImageService,
    context: &ImageContext,
) -> Result<ImageOutcome> {
    if request.mask.is_some() {
        return Err(service.refuses("does not accept a mask"));
    }
    let bearer = format!("Bearer {}", service.key());
    let headers = headers(&[("authorization", &bearer)], &service.headers)?;
    (0..request.count).for_each(|index| context.report(ImageStep::drawing(index)));
    let url = service.url("/api/v1/services/aigc/multimodal-generation/generation");
    let call = Call::json(url, headers, &body(request));
    let value = call_json(context, service, &call).await?;
    let answer: Answer = expect(service, value.clone())?;
    match answer.code.as_deref() {
        Some("DataInspectionFailed") => {
            return Err(moderation(failure_of(service, &value, None).message));
        }
        Some(code) if !code.is_empty() => return Err(failure_of(service, &value, None)),
        _ => {}
    }
    let links: Vec<String> = answer
        .output
        .into_iter()
        .flat_map(|output| output.choices)
        .flat_map(|choice| choice.message.content)
        .filter_map(|content| content.image.filter(|image| !image.is_empty()))
        .collect();
    if links.is_empty() {
        return Err(service.no_picture());
    }
    let mut outcome = download_all(context, service, &links).await?;
    outcome.notes.splice(
        0..0,
        ignored(
            service,
            &[
                ("quality", &request.quality),
                ("background", &request.background),
            ],
        ),
    );
    Ok(outcome)
}
