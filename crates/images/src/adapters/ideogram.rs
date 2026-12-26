//! Ideogram generation and precise edit.

use fl_base::Result;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{ignored, object, with_extra};
use crate::context::ImageContext;
use crate::download::download_all;
use crate::error::moderation;
use crate::frame::frame_size;
use crate::http::{call_json, expect};
use crate::mask::white_mask;
use crate::request::{Call, Part, headers};
use crate::types::{ImageInput, ImageOutcome, ImageRequest, ImageService, ImageStep};

#[derive(Deserialize)]
struct Answer {
    #[serde(default)]
    data: Vec<Picture>,
}

#[derive(Deserialize)]
struct Picture {
    url: Option<String>,
    is_image_safe: Option<bool>,
}

fn edit_form(request: &ImageRequest, first: &ImageInput) -> Result<Vec<Part>> {
    let mut parts = vec![
        Part::text("prompt", request.prompt.clone()),
        Part::text("num_images", request.count.to_string()),
        Part::file("image", first),
    ];
    let references = request.images.iter().skip(1);
    parts.extend(references.map(|image| Part::file("reference_images", image)));
    if let Some(mask) = &request.mask {
        parts.push(Part::file("mask", &white_mask(mask)?));
    }
    let extra = request.extra_body.iter().flatten();
    parts.extend(extra.map(|(name, value)| Part::value(name, value)));
    Ok(parts)
}

fn generation(request: &ImageRequest) -> Value {
    let mut body = object(json!({ "prompt": request.prompt, "num_images": request.count }));
    let (ratio, resolution) = (
        request.aspect_ratio.as_deref(),
        request.resolution.as_deref(),
    );
    if ratio.is_some() || resolution.is_some() {
        let (width, height) = frame_size(ratio, resolution, None);
        body.insert("size".to_owned(), json!(format!("{width}x{height}")));
    }
    if let Some(quality) = &request.quality {
        body.insert("quality".to_owned(), json!(quality));
    }
    with_extra(body, request)
}

pub(super) async fn run(
    request: &ImageRequest,
    service: &ImageService,
    context: &ImageContext,
) -> Result<ImageOutcome> {
    let headers = headers(&[("api-key", service.key())], &service.headers)?;
    let first = request.images.first();
    if request.mask.is_some() && first.is_none() {
        return Err(service.refuses("does not accept a mask without an input image"));
    }
    let mut notes = ignored(service, &[("background", &request.background)]);
    (0..request.count).for_each(|index| context.report(ImageStep::drawing(index)));
    let call = match first {
        Some(first) => {
            notes.extend(ignored(
                service,
                &[
                    ("aspectRatio", &request.aspect_ratio),
                    ("resolution", &request.resolution),
                    ("quality", &request.quality),
                ],
            ));
            let url = service.url(&format!("/image/precise-edit/{}", request.model));
            Call::form(url, headers, edit_form(request, first)?)
        }
        None => {
            let url = service.url(&format!("/image/generate/{}", request.model));
            Call::json(url, headers, &generation(request))
        }
    };
    let answer: Answer = expect(service, call_json(context, service, &call).await?)?;
    let mut links = Vec::new();
    let mut refused = false;
    for picture in answer.data {
        if picture.is_image_safe == Some(false) {
            refused = true;
            notes.push(format!("One picture was refused by {}.", service.name));
        } else if let Some(url) = picture.url.filter(|url| !url.is_empty()) {
            links.push(url);
        }
    }
    if links.is_empty() {
        return Err(if refused {
            moderation(format!("{} refused the pictures", service.name))
        } else {
            service.no_picture()
        });
    }
    let mut outcome = download_all(context, service, &links).await?;
    notes.append(&mut outcome.notes);
    outcome.notes = notes;
    Ok(outcome)
}
