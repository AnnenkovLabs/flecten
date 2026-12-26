//! One module per wire format.

mod automatic1111;
mod black_forest_labs;
mod comfyui;
mod comfyui_graph;
mod comfyui_socket;
mod dashscope;
mod fal;
mod gemini;
mod ideogram;
mod openai_chat;
mod openai_fields;
mod openai_images;
mod openai_responses;
mod replicate;
mod stability;
mod stream;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use fl_base::Result;
use fl_proto::image_generation::ImageProtocol;
use serde_json::{Map, Value};

use crate::context::ImageContext;
use crate::types::{ImageInput, ImageOutcome, ImageRequest, ImageService};

pub(crate) async fn run(
    request: &ImageRequest,
    service: &ImageService,
    context: &ImageContext,
) -> Result<ImageOutcome> {
    match service.protocol {
        ImageProtocol::OpenaiImages => openai_images::run(request, service, context).await,
        ImageProtocol::OpenaiResponses => openai_responses::run(request, service, context).await,
        ImageProtocol::OpenaiChat => openai_chat::run(request, service, context).await,
        ImageProtocol::Gemini => gemini::run(request, service, context).await,
        ImageProtocol::BlackForestLabs => black_forest_labs::run(request, service, context).await,
        ImageProtocol::Fal => fal::run(request, service, context).await,
        ImageProtocol::Replicate => replicate::run(request, service, context).await,
        ImageProtocol::Ideogram => ideogram::run(request, service, context).await,
        ImageProtocol::Dashscope => dashscope::run(request, service, context).await,
        ImageProtocol::Stability => stability::run(request, service, context).await,
        ImageProtocol::Comfyui => comfyui::run(request, service, context).await,
        ImageProtocol::Automatic1111 => automatic1111::run(request, service, context).await,
    }
}

fn base64(image: &ImageInput) -> String {
    STANDARD.encode(&image.bytes)
}

fn data_uri(image: &ImageInput) -> String {
    format!("data:{};base64,{}", image.media_type, base64(image))
}

/// The person's extra fields replace the adapter's.
fn with_extra(mut body: Map<String, Value>, request: &ImageRequest) -> Value {
    if let Some(extra) = &request.extra_body {
        body.extend(extra.clone());
    }
    Value::Object(body)
}

/// Notes for the options that are set and have no effect.
fn ignored(service: &ImageService, options: &[(&str, &Option<String>)]) -> Vec<String> {
    let set = options.iter().filter(|(_, value)| value.is_some());
    set.map(|(name, _)| service.ignored(name)).collect()
}

/// An object literal for a request body.
fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}
