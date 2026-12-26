//! Black Forest Labs: a job per picture, polled until it is ready.

use fl_base::Result;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{base64, ignored, with_extra};
use crate::context::ImageContext;
use crate::download::{download, each, same_host};
use crate::error::{invalid, moderation};
use crate::frame::frame_size;
use crate::http::{call_json, expect, poll};
use crate::mask::white_mask;
use crate::request::{Call, headers};
use crate::types::{ImageOutcome, ImageRequest, ImageService, ImageStep};

const FLUX_3_MODELS: [&str; 2] = ["flux-3.1-image", "flux-3-image"];

#[derive(Deserialize)]
struct Job {
    #[serde(rename = "id")]
    _id: String,
    polling_url: String,
}

#[derive(Deserialize)]
struct Status {
    status: State,
    progress: Option<Value>,
    result: Option<Ready>,
    details: Option<Value>,
}

#[derive(Deserialize)]
enum State {
    Pending,
    Reasoning,
    Generating,
    Ready,
    #[serde(rename = "Request Moderated")]
    RequestModerated,
    #[serde(rename = "Content Moderated")]
    ContentModerated,
    Error,
    #[serde(rename = "Task not found")]
    TaskNotFound,
    #[serde(rename = "No Card Generated")]
    NoCard,
}

#[derive(Deserialize)]
struct Ready {
    sample: Option<String>,
}

/// One look at a job: the link of its picture once it is there.
fn read(
    context: &ImageContext,
    service: &ImageService,
    index: usize,
    value: Value,
) -> Result<Option<String>> {
    let status: Status = expect(service, value)?;
    let failed = |name: &str| invalid(format!("{}: {name}", service.name));
    let moderated = |name: &str| {
        let reasons = status
            .details
            .as_ref()
            .and_then(|details| details.get("Moderation Reasons"))
            .and_then(Value::as_array)
            .and_then(|list| list.iter().map(Value::as_str).collect::<Option<Vec<_>>>())
            .map(|list| list.join(", "))
            .filter(|text| !text.is_empty());
        moderation(format!(
            "{}: {}",
            service.name,
            reasons.as_deref().unwrap_or(name)
        ))
    };
    match status.status {
        State::Pending => context.report(ImageStep::queued(index)),
        State::Reasoning | State::Generating => {
            let progress = status
                .progress
                .as_ref()
                .and_then(Value::as_f64)
                .map(|done| {
                    let share = if done > 1.0 { done / 100.0 } else { done };
                    share.clamp(0.0, 1.0)
                });
            context.report(ImageStep {
                progress,
                ..ImageStep::drawing(index)
            });
        }
        State::Ready => {
            let sample = status.result.and_then(|result| result.sample);
            let sample = sample.filter(|link| !link.is_empty());
            return sample.map(Some).ok_or_else(|| service.no_picture());
        }
        State::RequestModerated => return Err(moderated("Request Moderated")),
        State::ContentModerated => return Err(moderated("Content Moderated")),
        State::Error => return Err(failed("Error")),
        State::TaskNotFound => return Err(failed("Task not found")),
        State::NoCard => return Err(failed("No Card Generated")),
    }
    Ok(None)
}

fn body(request: &ImageRequest) -> Result<serde_json::Map<String, Value>> {
    let mut body = serde_json::Map::new();
    body.insert("prompt".to_owned(), json!(request.prompt));
    let inputs: Vec<String> = request.images.iter().map(base64).collect();
    let (ratio, resolution) = (
        request.aspect_ratio.as_deref(),
        request.resolution.as_deref(),
    );
    if FLUX_3_MODELS.contains(&request.model.as_str()) {
        if !inputs.is_empty() {
            body.insert("images".to_owned(), json!(inputs));
        }
        if let Some(ratio) = ratio {
            body.insert("aspect_ratio".to_owned(), json!(ratio));
        }
        if let Some(resolution) = resolution {
            body.insert("resolution".to_owned(), json!(resolution.to_lowercase()));
        }
        if let Some(mask) = &request.mask {
            body.insert("mask".to_owned(), json!(base64(&white_mask(mask)?)));
        }
    } else {
        for (index, image) in inputs.into_iter().enumerate() {
            let field = match index {
                0 => "input_image".to_owned(),
                _ => format!("input_image_{}", index + 1),
            };
            body.insert(field, Value::String(image));
        }
        if ratio.is_some() || resolution.is_some() {
            let (width, height) = frame_size(ratio, resolution, None);
            body.insert("width".to_owned(), json!(width));
            body.insert("height".to_owned(), json!(height));
        }
    }
    Ok(body)
}

pub(super) async fn run(
    request: &ImageRequest,
    service: &ImageService,
    context: &ImageContext,
) -> Result<ImageOutcome> {
    if request.images.len() > 8 {
        return Err(service.refuses("accepts at most eight input images"));
    }
    if request.mask.is_some() && request.model != "flux-3.1-image" {
        return Err(service.refuses("does not accept a mask"));
    }
    let headers = headers(&[("x-key", service.key())], &service.headers)?;
    let url = service.url(&format!("/{}", request.model));
    let start = Call::json(url, headers.clone(), &with_extra(body(request)?, request));
    let mut outcome = each(context, request.count, |index| {
        let (start, headers) = (&start, &headers);
        async move {
            let job: Job = expect(service, call_json(context, service, start).await?)?;
            if reqwest::Url::parse(&job.polling_url).is_err() {
                return Err(service.unexpected());
            }
            if !same_host(service, &job.polling_url, Some("bfl.ai")) {
                return Err(service.refuses("returned a polling URL on another host"));
            }
            let status = Call::get(job.polling_url, headers.clone());
            let link = poll(context, service, &status, |value| {
                read(context, service, index, value)
            })
            .await?;
            download(context, service, &link).await
        }
    })
    .await?;
    outcome.notes.extend(ignored(
        service,
        &[
            ("quality", &request.quality),
            ("background", &request.background),
        ],
    ));
    Ok(outcome)
}
