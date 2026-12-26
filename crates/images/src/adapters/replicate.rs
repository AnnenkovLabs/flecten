//! Replicate: the model's own schema decides what is sent.

use fl_base::Result;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{data_uri, object};
use crate::context::ImageContext;
use crate::download::{cancellable, download, download_all, each, same_host};
use crate::error::invalid;
use crate::frame::frame_size;
use crate::http::{call_json, expect, poll};
use crate::mask::white_mask;
use crate::request::{Call, headers};
use crate::types::{ImageOutcome, ImageRequest, ImageService, ImageStep};

const PICTURE_FIELDS: [&str; 7] = [
    "image_input",
    "input_images",
    "images",
    "reference_images",
    "input_image",
    "image",
    "image_prompt",
];

#[derive(Deserialize)]
struct Status {
    status: State,
    output: Option<Output>,
    error: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum State {
    Starting,
    Processing,
    Succeeded,
    Failed,
    Canceled,
    Aborted,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Output {
    One(String),
    Many(Vec<String>),
}

#[derive(Deserialize)]
struct Job {
    #[serde(rename = "id")]
    _id: String,
    urls: Urls,
}

#[derive(Deserialize)]
struct Urls {
    get: String,
    cancel: String,
}

/// The input of the model, from the fields its schema names, and what had to be left out.
fn input(
    request: &ImageRequest,
    service: &ImageService,
    fields: &Map<String, Value>,
) -> Result<(Map<String, Value>, Vec<String>)> {
    let has = |name: &str| fields.contains_key(name);
    let mut input = object(json!({ "prompt": request.prompt }));
    let mut notes = Vec::new();
    let (ratio, resolution) = (
        request.aspect_ratio.as_deref(),
        request.resolution.as_deref(),
    );
    let mut sized = false;
    match ratio {
        Some(ratio) if has("aspect_ratio") => {
            input.insert("aspect_ratio".to_owned(), json!(ratio));
        }
        _ if (ratio.is_some() || resolution.is_some()) && has("width") && has("height") => {
            let (width, height) = frame_size(ratio, resolution, None);
            input.insert("width".to_owned(), json!(width));
            input.insert("height".to_owned(), json!(height));
            sized = true;
        }
        Some(_) => notes.push(service.ignored("aspectRatio")),
        None => {}
    }
    for (key, value) in [
        ("resolution", &request.resolution),
        ("quality", &request.quality),
        ("background", &request.background),
    ] {
        match value {
            Some(value) if has(key) => {
                input.insert(key.to_owned(), json!(value));
            }
            // A resolution that went into width and height was not ignored.
            Some(_) if !(sized && key == "resolution") => notes.push(service.ignored(key)),
            _ => {}
        }
    }
    if !request.images.is_empty() {
        let field = PICTURE_FIELDS.into_iter().find(|name| has(name));
        let field = field.ok_or_else(|| service.refuses("does not accept input images"))?;
        let mut pictures: Vec<String> = request.images.iter().map(data_uri).collect();
        let kind = fields.get(field).and_then(|field| field.get("type"));
        let value = if kind.and_then(Value::as_str) == Some("array") {
            json!(pictures)
        } else if pictures.len() > 1 {
            return Err(service.refuses("accepts one input image"));
        } else {
            json!(pictures.pop())
        };
        input.insert(field.to_owned(), value);
    }
    if let Some(mask) = &request.mask {
        if !has("mask") {
            return Err(service.refuses("does not accept a mask"));
        }
        input.insert("mask".to_owned(), json!(data_uri(&white_mask(mask)?)));
    }
    Ok((input, notes))
}

/// One look at a prediction: the links of its pictures once it is done.
fn read(
    context: &ImageContext,
    service: &ImageService,
    pictures: std::ops::Range<usize>,
    value: Value,
) -> Result<Option<Vec<String>>> {
    let status: Status = expect(service, value)?;
    let step: fn(usize) -> ImageStep = match status.status {
        State::Starting => ImageStep::queued,
        State::Processing => ImageStep::drawing,
        State::Succeeded => {
            let links = match status.output {
                Some(Output::One(link)) if !link.is_empty() => vec![link],
                Some(Output::Many(links)) if !links.is_empty() => links,
                _ => return Err(service.no_picture()),
            };
            return Ok(Some(links));
        }
        State::Failed => {
            let error = status.error.filter(|error| !error.is_empty());
            let error = error.as_deref().unwrap_or("failed");
            return Err(invalid(format!("{}: {error}", service.name)));
        }
        State::Canceled | State::Aborted => return Err(service.refuses("was canceled")),
    };
    pictures.for_each(|index| context.report(step(index)));
    Ok(None)
}

async fn predict(
    context: &ImageContext,
    service: &ImageService,
    start: &Call,
    pictures: std::ops::Range<usize>,
) -> Result<Vec<String>> {
    let created = call_json(context, service, start).await?;
    let job: Job = expect(service, created.clone())?;
    let urls = [&job.urls.get, &job.urls.cancel];
    if urls.iter().any(|url| reqwest::Url::parse(url).is_err()) {
        return Err(service.unexpected());
    }
    if !urls.iter().all(|url| same_host(service, url, None)) {
        return Err(service.refuses("returned a job URL on another host"));
    }
    let mut headers = start.headers.clone();
    headers.remove(reqwest::header::CONTENT_TYPE);
    let cancel = Call::post(job.urls.cancel.clone(), headers.clone());
    cancellable(context, context.cancel(cancel), async {
        if let Some(links) = read(context, service, pictures.clone(), created)? {
            return Ok(links);
        }
        let status = Call::get(job.urls.get.clone(), headers);
        poll(context, service, &status, |value| {
            read(context, service, pictures.clone(), value)
        })
        .await
    })
    .await
}

pub(super) async fn run(
    request: &ImageRequest,
    service: &ImageService,
    context: &ImageContext,
) -> Result<ImageOutcome> {
    let (model, version) = match request.model.split_once(':') {
        Some((model, version)) => (model, Some(version)),
        None => (request.model.as_str(), None),
    };
    let model_url = service.url(&format!("/models/{model}"));
    let bearer = format!("Bearer {}", service.key());
    let headers = headers(&[("authorization", &bearer)], &service.headers)?;
    let info = call_json(
        context,
        service,
        &Call::get(model_url.clone(), headers.clone()),
    )
    .await?;
    if !info.is_object() {
        return Err(service.unexpected());
    }
    let fields = info
        .pointer("/latest_version/openapi_schema/components/schemas/Input/properties")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();

    let (mut input, mut notes) = input(request, service, &fields)?;
    let count_field = ["num_outputs", "number_of_images"]
        .into_iter()
        .find(|name| fields.contains_key(*name));
    if let Some(field) = count_field {
        input.insert(field.to_owned(), json!(request.count));
    }
    input.extend(request.extra_body.clone().unwrap_or_default());
    let (url, body) = match version {
        None => (
            format!("{model_url}/predictions"),
            json!({ "input": input }),
        ),
        Some(version) => (
            service.url("/predictions"),
            json!({ "version": version, "input": input }),
        ),
    };
    let start = Call::json(url, headers, &body);

    let mut outcome = if count_field.is_some() {
        let links = predict(context, service, &start, 0..request.count).await?;
        download_all(context, service, &links).await?
    } else {
        each(context, request.count, |index| {
            let start = &start;
            async move {
                let links = predict(context, service, start, index..index + 1).await?;
                let link = links.first().ok_or_else(|| service.no_picture())?;
                download(context, service, link).await
            }
        })
        .await?
    };
    notes.append(&mut outcome.notes);
    outcome.notes = notes;
    Ok(outcome)
}
