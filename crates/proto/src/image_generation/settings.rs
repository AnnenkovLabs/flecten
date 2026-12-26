//! The `images` section of the settings.

use std::collections::HashSet;

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::{ImageProtocol, image_service_meta};
use crate::check::{count, ensure, join, len, opt_len, opt_trimmed, range, trimmed};
use crate::{Issue, Validate, parsed};

/// A configured service.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ImageServiceConfig {
    /// Name and protocol are for services outside the catalog.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol: Option<ImageProtocol>,
    /// Takes the address and key of this chat provider instead of its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key_env: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proxy: Option<String>,
    #[serde(default)]
    pub headers: IndexMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
    /// Chat model that calls the image tool. Only the Responses protocol needs one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat_model: Option<String>,
    /// ComfyUI graph in API format, as JSON text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workflow: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ImageModelConfig {
    /// The name the agent uses to pick this model.
    pub id: String,
    pub service: String,
    pub model: String,
    /// The person's own words: when the agent should pick this model.
    #[serde(default)]
    pub use_when: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extra_body: Option<Map<String, Value>>,
}

/// The first model is the default one. Without models the agent has no image tool.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ImagesConfig {
    pub services: IndexMap<String, ImageServiceConfig>,
    pub models: Vec<ImageModelConfig>,
}

/// Lowercase letters, digits, `.`, `_` and `-`, starting with a letter or digit, at most 64.
fn slug(text: &str, path: &str, key: &str) -> Result<(), Issue> {
    let ok = (1..=64).contains(&text.len())
        && !text.starts_with(['.', '_', '-'])
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b));
    ensure(ok, path, key, "Invalid string")
}

impl Validate for ImageServiceConfig {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        opt_trimmed(&mut self.name, 1, 80, path, "name")?;
        for (value, key) in [
            (&self.provider, "provider"),
            (&self.base_url, "baseUrl"),
            (&self.api_key, "apiKey"),
            (&self.api_key_env, "apiKeyEnv"),
            (&self.proxy, "proxy"),
            (&self.chat_model, "chatModel"),
        ] {
            opt_len(value, 1, usize::MAX, path, key)?;
        }
        if let Some(timeout) = self.timeout_ms {
            range(timeout as f64, 10_000.0, 3_600_000.0, path, "timeoutMs")?;
        }
        opt_len(&self.workflow, 2, 1_000_000, path, "workflow")
    }
}

impl Validate for ImageModelConfig {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        slug(&self.id, path, "id")?;
        slug(&self.service, path, "service")?;
        trimmed(&mut self.model, 1, 300, path, "model")?;
        len(&self.use_when, 0, 2_000, path, "useWhen")
    }
}

impl Validate for ImagesConfig {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        for (id, service) in &mut self.services {
            let at = join(path, "services");
            slug(id, &at, id)?;
            service.validate(&join(&at, id))?;
        }
        count(self.models.len(), 0, 16, path, "models")?;
        self.models.validate(&join(path, "models"))?;
        let mut seen = HashSet::new();
        for (index, model) in self.models.iter().enumerate() {
            let at = join(&join(path, "models"), &index.to_string());
            if !seen.insert(&model.id) {
                let message = format!("duplicate image model name \"{}\"", model.id);
                return Err(Issue::at(&at, "id", message));
            }
            let custom = self.services.get(&model.service).and_then(|s| s.protocol);
            if image_service_meta(&model.service).is_none() && custom.is_none() {
                let message = format!("unknown image service \"{}\"", model.service);
                return Err(Issue::at(&at, "service", message));
            }
        }
        Ok(())
    }
}

parsed!(ImageServiceConfig, ImageModelConfig, ImagesConfig);
