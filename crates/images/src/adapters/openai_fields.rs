//! The fields of an OpenAI Images request in the dialect of the service.

use fl_proto::image_generation::{DialectFeature, DialectFrame, DialectInputs};
use serde_json::{Map, Value, json};

use super::data_uri;
use crate::frame::frame_size;
use crate::request::Part;
use crate::types::{ImageRequest, ImageService};

pub(super) fn fields(
    request: &ImageRequest,
    service: &ImageService,
    batch: bool,
    notes: &mut Vec<String>,
) -> Map<String, Value> {
    let dialect = &service.dialect;
    let mut fields = Map::new();
    let mut put = |name: &str, value: Value| {
        fields.insert(name.to_owned(), value);
    };
    put("model", json!(request.model));
    put("prompt", json!(request.prompt));
    if batch && request.count > 1 {
        put("n", json!(request.count));
    }
    let (ratio, resolution) = (
        request.aspect_ratio.as_deref(),
        request.resolution.as_deref(),
    );
    match dialect.frame {
        DialectFrame::Size if ratio.is_some() || resolution.is_some() => {
            let (width, height) = frame_size(ratio, resolution, dialect.default_resolution);
            put("size", json!(format!("{width}x{height}")));
        }
        DialectFrame::Size => {}
        DialectFrame::Aspect => {
            if let Some(ratio) = ratio {
                put("aspect_ratio", json!(ratio));
            }
            if let Some(resolution) = resolution {
                let value = if service.id == "xai" {
                    resolution.to_lowercase()
                } else {
                    resolution.to_owned()
                };
                put(
                    dialect.resolution_field.unwrap_or("resolution"),
                    json!(value),
                );
            }
        }
    }
    if let Some(quality) = &request.quality {
        if dialect.supports.contains(&DialectFeature::Quality) {
            put("quality", json!(quality));
        } else {
            notes.push(service.ignored("quality"));
        }
    }
    if let Some(background) = &request.background {
        if dialect.supports.contains(&DialectFeature::Background) {
            put("background", json!(background));
            if background == "transparent" {
                put("output_format", json!("png"));
            }
        } else {
            notes.push(service.ignored("background"));
        }
    }
    if dialect.ask_base64 {
        put("response_format", json!("b64_json"));
    }
    if dialect.stream {
        put("stream", json!(true));
    }
    if let Some(drafts) = dialect.drafts.filter(|drafts| *drafts > 0) {
        put("partial_images", json!(drafts));
    }
    input_fields(request, dialect.inputs, &mut put);
    if let Some(watermark) = dialect.watermark {
        put("watermark", json!(watermark));
    }
    fields
}

fn input_fields(request: &ImageRequest, inputs: DialectInputs, put: &mut impl FnMut(&str, Value)) {
    let urls: Vec<String> = request.images.iter().map(data_uri).collect();
    if urls.is_empty() {
        return;
    }
    match inputs {
        DialectInputs::Multipart => {}
        DialectInputs::Json => {
            let mut images: Vec<Value> = urls
                .iter()
                .map(|url| json!({ "url": url, "type": "image_url" }))
                .collect();
            if images.len() == 1 {
                put("image", images.remove(0));
            } else {
                put("images", Value::Array(images));
            }
        }
        DialectInputs::InputReferences => {
            let references = urls
                .iter()
                .map(|url| json!({ "type": "image_url", "image_url": { "url": url } }));
            put("input_references", references.collect());
        }
        DialectInputs::Image if urls.len() == 1 => put("image", json!(urls[0])),
        DialectInputs::Image => put("image", json!(urls)),
    }
}

/// The multipart form of an edit; the person's extra fields replace any of the same name.
pub(super) fn edit_form(fields: &Map<String, Value>, request: &ImageRequest) -> Vec<Part> {
    let mut parts: Vec<Part> = fields
        .iter()
        .map(|(name, value)| Part::value(name, value))
        .collect();
    let field = if request.images.len() == 1 {
        "image"
    } else {
        "image[]"
    };
    parts.extend(request.images.iter().map(|image| Part::file(field, image)));
    parts.extend(request.mask.iter().map(|mask| Part::file("mask", mask)));
    for (name, value) in request.extra_body.iter().flatten() {
        parts.retain(|part| part.name() != name);
        parts.push(Part::value(name, value));
    }
    parts
}
