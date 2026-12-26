//! What goes into a generation and what comes out.

use std::time::Duration;

use bytes::Bytes;
use fl_proto::image_generation::{ImageProtocol, ImageStage, OpenAiImagesDialect};
use indexmap::IndexMap;
use serde_json::{Map, Value};

use crate::error::invalid;

/// A picture given to a service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageInput {
    pub bytes: Bytes,
    pub media_type: String,
    pub name: String,
}

/// One request for pictures.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ImageRequest {
    pub prompt: String,
    pub model: String,
    pub count: usize,
    /// One of `IMAGE_ASPECT_RATIOS`.
    pub aspect_ratio: Option<String>,
    /// "1K", "2K" or "4K".
    pub resolution: Option<String>,
    /// "low", "medium" or "high".
    pub quality: Option<String>,
    /// "transparent" or "opaque".
    pub background: Option<String>,
    pub images: Vec<ImageInput>,
    /// Transparent pixels mark the area to change. Adapters convert other conventions.
    pub mask: Option<ImageInput>,
    pub extra_body: Option<Map<String, Value>>,
}

/// A service with its address and key already resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageService {
    pub id: String,
    pub name: String,
    pub protocol: ImageProtocol,
    pub dialect: OpenAiImagesDialect,
    pub base_url: String,
    pub api_key: Option<String>,
    pub headers: IndexMap<String, String>,
    pub proxy: Option<String>,
    pub timeout: Duration,
    pub chat_model: Option<String>,
    pub workflow: Option<String>,
}

impl ImageService {
    pub(crate) fn key(&self) -> &str {
        self.api_key.as_deref().unwrap_or_default()
    }

    pub(crate) fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base_url)
    }

    pub(crate) fn unexpected(&self) -> fl_base::Error {
        invalid(format!("{} answered in an unexpected format", self.name))
    }

    pub(crate) fn no_picture(&self) -> fl_base::Error {
        crate::error::empty(format!("{} returned no picture", self.name))
    }

    pub(crate) fn refuses(&self, what: &str) -> fl_base::Error {
        invalid(format!("{} {what}", self.name))
    }

    /// Notes that an option of the request has no effect here.
    pub(crate) fn ignored(&self, option: &str) -> String {
        format!("{} ignored {option}.", self.name)
    }
}

/// A finished picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedImage {
    pub bytes: Bytes,
    pub media_type: &'static str,
    pub revised_prompt: Option<String>,
}

/// The pictures of a request.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImageOutcome {
    pub images: Vec<GeneratedImage>,
    /// Facts the agent must know: an ignored option, a picture that failed while others arrived.
    pub notes: Vec<String>,
}

/// Where one picture of a running request is.
#[derive(Debug, Clone, PartialEq)]
pub struct ImageStep {
    pub index: usize,
    pub stage: ImageStage,
    pub progress: Option<f64>,
    pub preview: Option<Bytes>,
}

impl ImageStep {
    pub(crate) fn queued(index: usize) -> Self {
        Self {
            index,
            stage: ImageStage::Queued,
            progress: None,
            preview: None,
        }
    }

    pub(crate) fn drawing(index: usize) -> Self {
        Self {
            stage: ImageStage::Drawing,
            ..Self::queued(index)
        }
    }
}
