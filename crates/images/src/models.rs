//! The models a service offers.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use fl_base::{BoxFuture, Result};
use fl_proto::image_generation::{ImageModelName, ImageProtocol};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::context::ImageContext;
use crate::http::{call_json, expect};
use crate::request::{Call, headers};
use crate::types::ImageService;

const MAX_MODELS: usize = 1_000;
const WITHOUT_OPENAI_LIST: [&str; 3] = ["seedream", "recraft", "minimax"];

/// The answer of a check of a service.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ImageModels {
    /// False when the service has no list to ask for, so the connection was not checked.
    pub checked: bool,
    pub models: Vec<ImageModelName>,
}

#[derive(Deserialize)]
struct Listed {
    data: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    id: String,
    name: Option<String>,
    architecture: Option<Architecture>,
}

#[derive(Deserialize)]
struct Architecture {
    output_modalities: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct GeminiList {
    models: Vec<GeminiModel>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GeminiModel {
    name: String,
    display_name: Option<String>,
    #[serde(default)]
    supported_generation_methods: Vec<String>,
}

#[derive(Deserialize)]
struct ReplicateList {
    models: Vec<ReplicateModel>,
}

#[derive(Deserialize)]
struct ReplicateModel {
    owner: String,
    name: String,
}

#[derive(Deserialize)]
struct Checkpoint {
    title: String,
}

fn named(id: String, name: Option<String>) -> ImageModelName {
    let name = name
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| id.clone());
    ImageModelName { id, name }
}

async fn get<T: DeserializeOwned>(
    context: &ImageContext,
    service: &ImageService,
    path: &str,
    auth: Option<(&str, String)>,
) -> Result<T> {
    let own: Vec<(&str, &str)> = auth
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    let call = Call::get(service.url(path), headers(&own, &service.headers)?);
    expect(service, call_json(context, service, &call).await?)
}

/// Checks the connection and lists what the service offers, at most a thousand models.
pub fn list_image_models<'a>(
    service: &'a ImageService,
    context: &'a ImageContext,
) -> BoxFuture<'a, Result<ImageModels>> {
    Box::pin(async move {
        let Some(mut models) = list(service, context).await? else {
            return Ok(ImageModels::default());
        };
        models.truncate(MAX_MODELS);
        Ok(ImageModels {
            checked: true,
            models,
        })
    })
}

async fn list(
    service: &ImageService,
    context: &ImageContext,
) -> Result<Option<Vec<ImageModelName>>> {
    let bearer = || Some(("authorization", format!("Bearer {}", service.key())));
    let models = match service.protocol {
        ImageProtocol::OpenaiImages
            if service.dialect.azure || WITHOUT_OPENAI_LIST.contains(&service.id.as_str()) =>
        {
            return Ok(None);
        }
        protocol @ (ImageProtocol::OpenaiImages
        | ImageProtocol::OpenaiResponses
        | ImageProtocol::OpenaiChat) => {
            let own = service
                .dialect
                .models_path
                .filter(|_| protocol == ImageProtocol::OpenaiImages);
            let listed: Listed = get(context, service, own.unwrap_or("/models"), bearer()).await?;
            let draws = |entry: &Entry| {
                protocol != ImageProtocol::OpenaiChat
                    || entry
                        .architecture
                        .as_ref()
                        .and_then(|architecture| architecture.output_modalities.as_ref())
                        .is_none_or(|out| out.iter().any(|kind| kind == "image"))
            };
            let entries = listed.data.into_iter().filter(draws);
            entries.map(|entry| named(entry.id, entry.name)).collect()
        }
        ImageProtocol::Gemini => {
            let key = Some(("x-goog-api-key", service.key().to_owned()));
            let listed: GeminiList = get(context, service, "/models?pageSize=1000", key).await?;
            listed
                .models
                .into_iter()
                .filter(|model| {
                    model
                        .supported_generation_methods
                        .iter()
                        .any(|m| m == "generateContent")
                })
                .map(|model| {
                    let id = model.name.strip_prefix("models/").unwrap_or(&model.name);
                    named(id.to_owned(), model.display_name)
                })
                .collect()
        }
        ImageProtocol::Replicate => {
            let path = "/collections/text-to-image";
            let listed: ReplicateList = get(context, service, path, bearer()).await?;
            let ids = listed.models.into_iter();
            ids.map(|model| named(format!("{}/{}", model.owner, model.name), None))
                .collect()
        }
        ImageProtocol::Comfyui => {
            let path = "/object_info/CheckpointLoaderSimple";
            let info: Value = get(context, service, path, None).await?;
            let names = info.pointer("/CheckpointLoaderSimple/input/required/ckpt_name/0");
            let names: Vec<String> =
                expect(service, names.cloned().ok_or_else(|| service.unexpected())?)?;
            names.into_iter().map(|id| named(id, None)).collect()
        }
        ImageProtocol::Automatic1111 => {
            let auth = service
                .api_key
                .as_ref()
                .map(|key| ("authorization", format!("Basic {}", STANDARD.encode(key))));
            let listed: Vec<Checkpoint> =
                get(context, service, "/sdapi/v1/sd-models", auth).await?;
            listed
                .into_iter()
                .map(|entry| named(entry.title, None))
                .collect()
        }
        ImageProtocol::BlackForestLabs
        | ImageProtocol::Fal
        | ImageProtocol::Ideogram
        | ImageProtocol::Dashscope
        | ImageProtocol::Stability => return Ok(None),
    };
    Ok(Some(models))
}
