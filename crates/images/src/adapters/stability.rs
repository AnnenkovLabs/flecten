//! Stability AI stable image routes.

use fl_base::Result;
use serde::Deserialize;

use super::ignored;
use crate::context::ImageContext;
use crate::download::{decode_image, each};
use crate::error::moderation;
use crate::http::{call_json, expect};
use crate::mask::white_mask;
use crate::request::{Call, Part, headers};
use crate::types::{ImageInput, ImageOutcome, ImageRequest, ImageService, ImageStep};

#[derive(Deserialize)]
struct Answer {
    image: Option<String>,
    finish_reason: Option<String>,
}

fn form(request: &ImageRequest, mask: Option<&ImageInput>, sd3: bool) -> Vec<Part> {
    let mut parts = vec![
        Part::text("prompt", request.prompt.clone()),
        Part::text("output_format", "png"),
    ];
    let model = request.model.as_str();
    if mask.is_none() && sd3 && model != "sd3" {
        parts.push(Part::text("model", model));
    }
    if let Some(input) = request.images.first() {
        parts.push(Part::file("image", input));
        match mask {
            Some(mask) => parts.push(Part::file("mask", mask)),
            None => {
                parts.push(Part::text("strength", "0.6"));
                if sd3 {
                    parts.push(Part::text("mode", "image-to-image"));
                }
            }
        }
    } else if let Some(ratio) = &request.aspect_ratio {
        parts.push(Part::text("aspect_ratio", ratio.clone()));
    }
    let extra = request.extra_body.iter().flatten();
    parts.extend(extra.map(|(name, value)| Part::value(name, value)));
    parts
}

pub(super) async fn run(
    request: &ImageRequest,
    service: &ImageService,
    context: &ImageContext,
) -> Result<ImageOutcome> {
    let has_input = !request.images.is_empty();
    let model = request.model.as_str();
    if request.images.len() > 1 {
        return Err(service.refuses("accepts one input image"));
    }
    if request.mask.is_some() && !has_input {
        return Err(service.refuses("does not accept a mask without an input image"));
    }
    if model == "core" && has_input && request.mask.is_none() {
        return Err(service.refuses(&format!("does not accept input images for {model}")));
    }

    let mask = request.mask.as_ref().map(white_mask).transpose()?;
    let sd3 = model != "ultra" && model != "core";
    let route = match &mask {
        Some(_) => "edit/inpaint".to_owned(),
        None => format!("generate/{}", if sd3 { "sd3" } else { model }),
    };
    let bearer = format!("Bearer {}", service.key());
    let headers = headers(
        &[("authorization", &bearer), ("accept", "application/json")],
        &service.headers,
    )?;
    let url = service.url(&format!("/stable-image/{route}"));
    let call = Call::form(url, headers, form(request, mask.as_ref(), sd3));
    let mut outcome = each(context, request.count, |index| {
        let call = &call;
        async move {
            context.report(ImageStep::drawing(index));
            let answer: Answer = expect(service, call_json(context, service, call).await?)?;
            if let Some(reason) = answer
                .finish_reason
                .filter(|reason| reason == "CONTENT_FILTERED")
            {
                return Err(moderation(format!("{}: {reason}", service.name)));
            }
            let image = answer.image.filter(|image| !image.is_empty());
            decode_image(&image.ok_or_else(|| service.no_picture())?)
        }
    })
    .await?;

    if has_input && request.aspect_ratio.is_some() {
        outcome.notes.push(service.ignored("aspectRatio"));
    }
    outcome.notes.extend(ignored(
        service,
        &[
            ("resolution", &request.resolution),
            ("quality", &request.quality),
            ("background", &request.background),
        ],
    ));
    Ok(outcome)
}
