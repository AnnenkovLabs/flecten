//! Image generation: live progress, the service catalog's types and the `images` settings.

mod services;
mod settings;

use serde::{Deserialize, Serialize};

use crate::check::{ensure, opt_number, range};
use crate::{Issue, Validate, parsed, str_enum};

pub use services::IMAGE_SERVICES;
pub use settings::{ImageModelConfig, ImageServiceConfig, ImagesConfig};

str_enum!(ImageStage { Queued = "queued", Drawing = "drawing" });
str_enum!(PreviewMediaType { Png = "image/png", Jpeg = "image/jpeg" });

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImagePreview {
    pub media_type: PreviewMediaType,
    pub data: String,
}

/// Live state of one picture while its tool call runs. Never on disk.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImageProgress {
    /// Position of the picture inside the call.
    pub index: u64,
    pub stage: ImageStage,
    /// Share of the work the service reports. Absent when it reports none.
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "opt_number")]
    pub progress: Option<f64>,
    /// Unfinished picture sent by the service, downscaled for the interface.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview: Option<ImagePreview>,
}

/// Payload of `tool.output`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolOutputEvent {
    pub session_id: String,
    pub call_id: String,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<ImageProgress>,
}

str_enum!(ImageProtocol {
    OpenaiImages = "openai-images", OpenaiResponses = "openai-responses", OpenaiChat = "openai-chat",
    Gemini = "gemini", BlackForestLabs = "black-forest-labs", Fal = "fal", Replicate = "replicate",
    Ideogram = "ideogram", Dashscope = "dashscope", Stability = "stability", Comfyui = "comfyui",
    Automatic1111 = "automatic1111",
});
str_enum!(
    /// `multipart` and `json` post to /edits, the other two add a field to /generations.
    DialectInputs { Multipart = "multipart", Json = "json", InputReferences = "input_references", Image = "image" }
);
str_enum!(
    /// `size` is WIDTHxHEIGHT, `aspect` a ratio plus a resolution class.
    DialectFrame { Size = "size", Aspect = "aspect" }
);
str_enum!(DialectFeature { Quality = "quality", Background = "background", Mask = "mask" });
str_enum!(ImageKeyNeed { Required = "required", Optional = "optional", None = "none" });

/// How a service departs from the OpenAI Images API.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenAiImagesDialect {
    pub inputs: DialectInputs,
    pub frame: DialectFrame,
    /// Services that answer with links unless asked for base64.
    pub ask_base64: bool,
    /// Answers over SSE. One request then makes one picture.
    pub stream: bool,
    /// How many unfinished pictures to ask for along the way.
    pub drafts: Option<u32>,
    /// False when `n` is not understood and every picture needs its own request.
    pub batch: bool,
    /// Request fields beyond the common ones that the service understands.
    pub supports: &'static [DialectFeature],
    /// Name of the resolution field in `aspect` frames.
    pub resolution_field: Option<&'static str>,
    /// Picture size when only a shape was asked for ("1K" or "2K").
    pub default_resolution: Option<&'static str>,
    /// The `watermark` field to always send.
    pub watermark: Option<bool>,
    pub models_path: Option<&'static str>,
    /// Azure puts the deployment into the path and the key into `api-key`.
    pub azure: bool,
    pub path: Option<&'static str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageServiceMeta {
    pub id: &'static str,
    pub name: &'static str,
    pub protocol: ImageProtocol,
    pub base_url: &'static str,
    pub api_key_env: Option<&'static str>,
    pub key: ImageKeyNeed,
    pub dialect: Option<OpenAiImagesDialect>,
    pub models: &'static [&'static str],
}

const OPENAI_DIALECT: OpenAiImagesDialect = OpenAiImagesDialect {
    inputs: DialectInputs::Multipart,
    frame: DialectFrame::Size,
    ask_base64: false,
    stream: false,
    drafts: None,
    batch: true,
    supports: &[
        DialectFeature::Quality,
        DialectFeature::Background,
        DialectFeature::Mask,
    ],
    resolution_field: None,
    default_resolution: None,
    watermark: None,
    models_path: None,
    azure: false,
    path: None,
};

pub fn image_service_meta(id: &str) -> Option<&'static ImageServiceMeta> {
    IMAGE_SERVICES.iter().find(|service| service.id == id)
}

pub fn image_protocol_of(id: &str, entry: Option<&ImageServiceConfig>) -> Option<ImageProtocol> {
    image_service_meta(id)
        .map(|meta| meta.protocol)
        .or_else(|| entry?.protocol)
}

pub fn image_dialect_of(id: &str) -> OpenAiImagesDialect {
    image_service_meta(id)
        .and_then(|meta| meta.dialect)
        .unwrap_or(OPENAI_DIALECT)
}

/// Where the service's own key may be sent. A stored key is bound to this address.
pub fn image_service_address(id: &str, entry: Option<&ImageServiceConfig>) -> String {
    let address = entry
        .and_then(|entry| entry.base_url.as_deref())
        .or_else(|| image_service_meta(id).map(|meta| meta.base_url))
        .unwrap_or_default();
    crate::check::js_trim(address)
        .trim_end_matches('/')
        .to_owned()
}

/// The name under which the service's key is stored.
pub fn image_secret_key(id: &str) -> String {
    format!("images:{id}")
}

str_enum!(ImageKeySource { Env = "env", Stored = "stored", Provider = "provider", None = "none" });

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageServiceInfo {
    pub id: String,
    pub name: String,
    pub protocol: ImageProtocol,
    pub key_source: ImageKeySource,
    /// Address and key are in place, so a model of this service can run.
    pub ready: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImageModelName {
    pub id: String,
    pub name: String,
}

/// Answer of `images.models`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImageModelsResult {
    pub ok: bool,
    pub message: String,
    /// False when the service has no list to ask for, so the connection was not checked.
    pub checked: bool,
    pub models: Vec<ImageModelName>,
}

pub const IMAGE_ASPECT_RATIOS: [&str; 8] =
    ["1:1", "3:2", "2:3", "4:3", "3:4", "16:9", "9:16", "21:9"];
pub const MAX_IMAGES_PER_CALL: usize = 4;

/// One saved picture of a finished `generate_image` call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedImage {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachment_id: Option<String>,
    pub media_type: String,
    pub bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
}

str_enum!(GeneratedImagesKind { GeneratedImages = "generated_images" });

/// `data` of a finished `generate_image` call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneratedImagesData {
    pub kind: GeneratedImagesKind,
    pub model: String,
    pub prompt: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revised_prompt: Option<String>,
    pub requested: u32,
    pub images: Vec<SavedImage>,
}

impl Validate for ImageProgress {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        if let Some(progress) = self.progress {
            range(progress, 0.0, 1.0, path, "progress")?;
        }
        let data = self
            .preview
            .as_ref()
            .is_none_or(|preview| !preview.data.is_empty());
        ensure(
            data,
            path,
            "preview.data",
            "Too short: expected at least 1 characters",
        )
    }
}

parsed!(ImageProgress);
