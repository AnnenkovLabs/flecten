//! The models the signed-in plan offers.

use std::time::Duration;

use fl_base::error::codes;
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_config::{Modalities, ModelCompat, ModelConfig, ReasoningMode};
use fl_proto::reasoning_effort::ReasoningEffort;
use indexmap::IndexMap;
use serde::Deserialize;
use serde_json::Value;

use super::pool::ChatGptPool;
use super::requests::ChatGptCall;

// shortcut: ChatGPT hides models that need a newer client; raise this with Codex releases.
const CODEX_CLIENT_VERSION: &str = "0.177.4";
const TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Deserialize)]
struct Catalog {
    models: Vec<Value>,
}

#[derive(Deserialize)]
struct Level {
    effort: String,
}

fn text_only() -> Vec<String> {
    vec!["text".to_owned()]
}

#[derive(Deserialize)]
struct Entry {
    slug: String,
    display_name: Option<String>,
    context_window: Option<u64>,
    #[serde(default)]
    supported_reasoning_levels: Vec<Level>,
    #[serde(default = "text_only")]
    input_modalities: Vec<String>,
    visibility: String,
    priority: f64,
    supports_reasoning_effort_updates: Option<bool>,
}

impl Entry {
    fn is_valid(&self) -> bool {
        !self.slug.is_empty()
            && self.context_window != Some(0)
            && self.display_name.as_deref() != Some("")
    }

    fn config(self) -> ModelConfig {
        let levels = self
            .supported_reasoning_levels
            .iter()
            .filter_map(|level| ReasoningEffort::from_name(&level.effort))
            .collect();
        ModelConfig {
            name: Some(self.display_name.unwrap_or(self.slug)),
            context: self.context_window,
            tools: Some(true),
            reasoning: Some(true),
            reasoning_mode: Some(ReasoningMode::Effort),
            reasoning_levels: Some(levels),
            audio: self
                .input_modalities
                .iter()
                .any(|kind| kind == "audio")
                .then_some(true),
            video: self
                .input_modalities
                .iter()
                .any(|kind| kind == "video")
                .then_some(true),
            vision: Some(self.input_modalities.iter().any(|kind| kind == "image")),
            modalities: Some(Modalities {
                input: Some(self.input_modalities),
                output: None,
            }),
            temperature: Some(false),
            prompt_cache: Some(true),
            compat: Some(ModelCompat {
                effort_updates: Some(self.supports_reasoning_effort_updates == Some(true)),
                ..ModelCompat::default()
            }),
            ..ModelConfig::default()
        }
    }
}

/// The models in the order ChatGPT lists them, asked with `account` when it is given.
pub fn fetch_chatgpt_models(
    pool: &ChatGptPool,
    signal: &Abort,
    account: Option<&str>,
) -> BoxFuture<'static, Result<IndexMap<String, ModelConfig>>> {
    let signal = signal.with_timeout(TIMEOUT);
    let path = format!("codex/models?client_version={CODEX_CLIENT_VERSION}");
    let request = pool.request(&path, ChatGptCall::default(), &signal, account);
    Box::pin(async move {
        let failed = |message: String| Error::new(codes::PROVIDER_FAILED, message);
        let response = request.await?;
        if !response.is_ok() {
            let status = response.status;
            return Err(failed(format!(
                "ChatGPT refused the model list ({status})."
            )));
        }
        let listed: Catalog = fl_base::json::parse_as(&response.text().await?)?;
        let mut listed: Vec<Entry> = listed
            .models
            .into_iter()
            .filter_map(|value| Entry::deserialize(value).ok())
            .filter(|entry| entry.is_valid() && entry.visibility == "list")
            .collect();
        listed.sort_by(|a, b| a.priority.total_cmp(&b.priority));
        if listed.is_empty() {
            return Err(failed("ChatGPT returned no models.".to_owned()));
        }
        Ok(listed
            .into_iter()
            .map(|entry| (entry.slug.clone(), entry.config()))
            .collect())
    })
}
