//! AUTOMATIC1111: one blocking request, with progress asked on the side.

use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use fl_base::Result;
use reqwest::header::HeaderMap;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{base64 as encoded, ignored, object, with_extra};
use crate::context::ImageContext;
use crate::download::{cancellable, decode_base64, decode_image};
use crate::frame::frame_size;
use crate::http::{call_json, expect};
use crate::mask::white_mask;
use crate::request::{Call, headers};
use crate::types::{ImageOutcome, ImageRequest, ImageService, ImageStep};

const PROGRESS_INTERVAL: Duration = Duration::from_millis(1_000);

#[derive(Deserialize)]
struct Answer {
    #[serde(default)]
    images: Vec<String>,
}

#[derive(Deserialize)]
struct Progress {
    progress: Option<f64>,
    current_image: Option<String>,
}

/// Progress is optional and does not affect the generation request.
async fn watch_progress(context: &ImageContext, service: &ImageService, headers: &HeaderMap) {
    let url = service.url("/sdapi/v1/progress?skip_current_image=false");
    let call = Call::get(url, headers.clone());
    while context.signal.sleep(PROGRESS_INTERVAL).await.is_ok() {
        let Ok(value) = call_json(context, service, &call).await else {
            continue;
        };
        let Ok(seen) = expect::<Progress>(service, value) else {
            continue;
        };
        let preview = seen.current_image.filter(|image| !image.is_empty());
        context.report(ImageStep {
            progress: seen.progress.map(|done| done.clamp(0.0, 1.0)),
            preview: preview.map(|image| decode_base64(&image).into()),
            ..ImageStep::drawing(0)
        });
    }
}

fn body(request: &ImageRequest) -> Result<Value> {
    let ratio = request.aspect_ratio.as_deref();
    let (width, height) = frame_size(ratio, request.resolution.as_deref(), None);
    let mut body = object(json!({
        "prompt": request.prompt,
        "width": width,
        "height": height,
        "steps": 25,
        "batch_size": request.count,
        "override_settings_restore_afterwards": false,
    }));
    if request.model != "default" {
        let settings = json!({ "sd_model_checkpoint": request.model });
        body.insert("override_settings".to_owned(), settings);
    }
    if let Some(input) = request.images.first() {
        body.insert("init_images".to_owned(), json!([encoded(input)]));
        body.insert("denoising_strength".to_owned(), json!(0.6));
        if let Some(mask) = &request.mask {
            body.insert("mask".to_owned(), json!(encoded(&white_mask(mask)?)));
            body.insert("inpainting_mask_invert".to_owned(), json!(0));
        }
    }
    Ok(with_extra(body, request))
}

pub(super) async fn run(
    request: &ImageRequest,
    service: &ImageService,
    context: &ImageContext,
) -> Result<ImageOutcome> {
    if request.images.len() > 1 {
        return Err(service.refuses("accepts one input image"));
    }
    if request.mask.is_some() && request.images.is_empty() {
        return Err(service.refuses("does not accept a mask without an input image"));
    }
    let basic = service
        .api_key
        .as_ref()
        .map(|key| format!("Basic {}", STANDARD.encode(key)));
    let auth: Vec<(&str, &str)> = basic
        .iter()
        .map(|value| ("authorization", value.as_str()))
        .collect();
    let headers = headers(&auth, &service.headers)?;
    let route = if request.images.is_empty() {
        "txt2img"
    } else {
        "img2img"
    };
    let url = service.url(&format!("/sdapi/v1/{route}"));
    let call = Call::json(url, headers.clone(), &body(request)?);
    let interrupt = Call::post(service.url("/sdapi/v1/interrupt"), headers.clone());
    cancellable(context, context.cancel(interrupt), async {
        (0..request.count).for_each(|index| context.report(ImageStep::drawing(index)));
        let generation = call_json(context, service, &call);
        let progress = async {
            watch_progress(context, service, &headers).await;
            std::future::pending().await
        };
        let value = tokio::select! {
            result = generation => result,
            result = progress => result,
        }?;
        let answer: Answer = expect(service, value)?;
        if answer.images.is_empty() {
            return Err(service.no_picture());
        }
        let images = answer
            .images
            .iter()
            .take(request.count)
            .map(|data| decode_image(data))
            .collect::<Result<_>>()?;
        let notes = ignored(
            service,
            &[
                ("quality", &request.quality),
                ("background", &request.background),
            ],
        );
        Ok(ImageOutcome { images, notes })
    })
    .await
}
