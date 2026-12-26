//! A local or remote ComfyUI: one job at a time, followed by its socket and its history.

use fl_base::Result;
use fl_base::hash::{random_bytes, uuid};
use reqwest::header::HeaderMap;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tokio::sync::{Mutex, oneshot};

use super::comfyui_graph::{Graph, comfy_graph};
use super::comfyui_socket::{wait, watch};
use super::{ignored, object, with_extra};
use crate::context::ImageContext;
use crate::download::{cancellable, each, image_of};
use crate::error::{empty, invalid};
use crate::frame::frame_size;
use crate::http::{call_json, expect, poll, read_bytes, send};
use crate::request::{Call, Part, encode_component, headers};
use crate::types::{GeneratedImage, ImageOutcome, ImageRequest, ImageService, ImageStep};

const MAX_PICTURE_BYTES: usize = 64 * 1024 * 1024;

#[derive(Deserialize)]
struct Upload {
    name: String,
    subfolder: Option<String>,
}

#[derive(Deserialize)]
struct Job {
    prompt_id: String,
}

#[derive(Deserialize)]
struct Entry {
    status: Option<Status>,
    outputs: Option<Map<String, Value>>,
}

#[derive(Deserialize)]
struct Status {
    status_str: String,
}

#[derive(Deserialize)]
struct Output {
    images: Option<Vec<Picture>>,
}

#[derive(Deserialize, Clone)]
struct Picture {
    filename: String,
    subfolder: String,
    #[serde(rename = "type")]
    kind: String,
}

/// The picture of a finished job, or nothing while it runs.
fn finished(service: &ImageService, prompt: &str, value: Value) -> Result<Option<Picture>> {
    let mut history: Map<String, Value> = expect(service, value)?;
    let Some(entry) = history.remove(prompt) else {
        return Ok(None);
    };
    let entry: Entry = expect(service, entry)?;
    if entry
        .status
        .is_some_and(|status| status.status_str == "error")
    {
        return Err(invalid("ComfyUI could not finish the workflow"));
    }
    let Some(outputs) = entry.outputs else {
        return Ok(None);
    };
    let mut pictures = Vec::new();
    for output in outputs.into_iter().map(|(_, output)| output) {
        let output: Output = expect(service, output)?;
        pictures.extend(output.images.unwrap_or_default());
    }
    let saved = pictures.iter().find(|picture| picture.kind == "output");
    let picture = saved.or(pictures.first()).cloned();
    picture
        .map(Some)
        .ok_or_else(|| empty(format!("{} returned no picture", service.name)))
}

async fn upload(
    request: &ImageRequest,
    service: &ImageService,
    context: &ImageContext,
    headers: &HeaderMap,
) -> Result<Vec<String>> {
    let mut images = Vec::new();
    for input in &request.images {
        let parts = vec![Part::file("image", input), Part::text("overwrite", "true")];
        let call = Call::form(service.url("/upload/image"), headers.clone(), parts);
        let upload: Upload = expect(service, call_json(context, service, &call).await?)?;
        images.push(match upload.subfolder.filter(|folder| !folder.is_empty()) {
            Some(folder) => format!("{folder}/{}", upload.name),
            None => upload.name,
        });
    }
    Ok(images)
}

/// Waits for a queued job and fetches its picture; the job is stopped when nobody waits.
async fn follow(
    service: &ImageService,
    context: &ImageContext,
    headers: &HeaderMap,
    prompt: &str,
    index: usize,
) -> Result<GeneratedImage> {
    let stop = |path: &str, body: Value| {
        context.cancel(Call::json(service.url(path), headers.clone(), &body))
    };
    let interrupt = stop("/interrupt", json!({ "prompt_id": prompt }));
    let remove = stop("/queue", json!({ "delete": [prompt] }));
    let stop = Box::pin(async move {
        interrupt.await;
        remove.await;
    });
    cancellable(context, stop, async {
        context.report(ImageStep::queued(index));
        let path = format!("/history/{}", encode_component(prompt));
        let history = Call::get(service.url(&path), headers.clone());
        let picture = poll(context, service, &history, |value| {
            finished(service, prompt, value)
        })
        .await?;
        let query = format!(
            "/view?filename={}&subfolder={}&type={}",
            encode_component(&picture.filename),
            encode_component(&picture.subfolder),
            encode_component(&picture.kind),
        );
        let call = Call::get(service.url(&query), headers.clone());
        let response = send(context, service, &call).await?;
        image_of(read_bytes(context, response, MAX_PICTURE_BYTES).await?)
    })
    .await
}

pub(super) async fn run(
    request: &ImageRequest,
    service: &ImageService,
    context: &ImageContext,
) -> Result<ImageOutcome> {
    if request.mask.is_some() {
        return Err(service.refuses("does not accept a mask"));
    }
    if service.workflow.is_none() && !request.images.is_empty() {
        return Err(service.refuses("needs a workflow for input images"));
    }
    let headers = headers(&[], &service.headers)?;
    let images = upload(request, service, context, &headers).await?;
    let ratio = request.aspect_ratio.as_deref();
    let (width, height) = frame_size(ratio, request.resolution.as_deref(), None);
    // Jobs take turns, in the order of their pictures.
    let turn = Mutex::new(());
    let mut outcome = each(context, request.count, |index| {
        let (turn, headers, images) = (&turn, &headers, &images);
        async move {
            let _turn = turn.lock().await;
            context.signal.check()?;
            let graph = comfy_graph(&Graph {
                workflow: service.workflow.as_deref(),
                model: &request.model,
                prompt: &request.prompt,
                width,
                height,
                seed: u32::from_le_bytes(random_bytes()),
                images,
            })?;
            let client = uuid();
            let (opened, ready) = oneshot::channel();
            let job = async {
                wait(ready).await;
                context.signal.check()?;
                let body = object(json!({ "prompt": graph, "client_id": client }));
                let body = with_extra(body, request);
                let call = Call::json(service.url("/prompt"), headers.clone(), &body);
                let job: Job = expect(service, call_json(context, service, &call).await?)?;
                follow(service, context, headers, &job.prompt_id, index).await
            };
            let socket = async {
                watch(context, service, headers, &client, index, opened).await;
                std::future::pending().await
            };
            tokio::select! {
                result = job => result,
                result = socket => result,
            }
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
