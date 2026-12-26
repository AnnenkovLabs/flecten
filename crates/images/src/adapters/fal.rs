//! The queue of fal.

use fl_base::Result;
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{data_uri, with_extra};
use crate::context::ImageContext;
use crate::download::{cancellable, download_all, same_host};
use crate::frame::frame_size;
use crate::http::{call_json, expect, failure_of, poll};
use crate::mask::white_mask;
use crate::request::{Call, headers};
use crate::types::{ImageOutcome, ImageRequest, ImageService, ImageStep};

#[derive(Deserialize)]
struct Job {
    #[serde(rename = "request_id")]
    _id: String,
    status_url: String,
    response_url: String,
    cancel_url: String,
}

#[derive(Deserialize)]
struct Status {
    status: State,
}

#[derive(Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum State {
    InQueue,
    InProgress,
    Completed,
}

#[derive(Deserialize)]
struct Picture {
    url: String,
}

#[derive(Deserialize)]
struct Answer {
    images: Option<Vec<Picture>>,
    image: Option<Picture>,
}

fn body(request: &ImageRequest) -> Result<Map<String, Value>> {
    let mut body = Map::new();
    let mut put = |name: &str, value: Value| {
        body.insert(name.to_owned(), value);
    };
    put("prompt", json!(request.prompt));
    put("num_images", json!(request.count));
    for (name, value) in [
        ("aspect_ratio", &request.aspect_ratio),
        ("resolution", &request.resolution),
        ("quality", &request.quality),
        ("background", &request.background),
    ] {
        if let Some(value) = value {
            put(name, json!(value));
        }
    }
    let (ratio, resolution) = (
        request.aspect_ratio.as_deref(),
        request.resolution.as_deref(),
    );
    if ratio.is_some() || resolution.is_some() {
        let (width, height) = frame_size(ratio, resolution, None);
        put("image_size", json!({ "width": width, "height": height }));
    }
    let images: Vec<String> = request.images.iter().map(data_uri).collect();
    if let Some(first) = images.first() {
        put("image_url", json!(first));
        put("image_urls", json!(images));
    }
    if let Some(mask) = &request.mask {
        put("mask_url", json!(data_uri(&white_mask(mask)?)));
    }
    Ok(body)
}

pub(super) async fn run(
    request: &ImageRequest,
    service: &ImageService,
    context: &ImageContext,
) -> Result<ImageOutcome> {
    let key = format!("Key {}", service.key());
    let headers = headers(&[("authorization", &key)], &service.headers)?;
    let url = service.url(&format!("/{}", request.model));
    let start = Call::json(url, headers.clone(), &with_extra(body(request)?, request));
    let job: Job = expect(service, call_json(context, service, &start).await?)?;
    let urls = [&job.status_url, &job.response_url, &job.cancel_url];
    if urls.iter().any(|url| reqwest::Url::parse(url).is_err()) {
        return Err(service.unexpected());
    }
    if !urls.iter().all(|url| same_host(service, url, None)) {
        return Err(service.refuses("returned a job URL on another host"));
    }

    let cancel = Call::get(job.cancel_url.clone(), headers.clone()).method(Method::PUT);
    cancellable(context, context.cancel(cancel), async {
        let status = Call::get(job.status_url.clone(), headers.clone());
        poll(context, service, &status, |value| {
            let failed = value.get("error").is_some_and(|error| !error.is_null());
            let body = value.clone();
            let status: Status = expect(service, value)?;
            let step: fn(usize) -> ImageStep = match status.status {
                State::Completed if failed => return Err(failure_of(service, &body, None)),
                State::Completed => return Ok(Some(())),
                State::InQueue => ImageStep::queued,
                State::InProgress => ImageStep::drawing,
            };
            (0..request.count).for_each(|index| context.report(step(index)));
            Ok(None)
        })
        .await?;
        let answer = Call::get(job.response_url.clone(), headers.clone());
        let answer: Answer = expect(service, call_json(context, service, &answer).await?)?;
        let pictures = answer
            .images
            .unwrap_or_else(|| answer.image.into_iter().collect());
        if pictures.is_empty() {
            return Err(service.no_picture());
        }
        let links: Vec<String> = pictures.into_iter().map(|picture| picture.url).collect();
        download_all(context, service, &links).await
    })
    .await
}
