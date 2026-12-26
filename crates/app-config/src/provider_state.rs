use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use fl_base::error::MissingKey;
use fl_base::{Abort, Error};
use fl_config::{ModelConfig, ProviderConfig, SignIn};
use fl_events::provider::ModelRequest;
use fl_ports::{ModelProvider, ModelStream, OnRateLimit};
use fl_proto::model_name::format_model_name;
use fl_proto::provider_url::ProtocolHint;
use fl_provider_runtime::{EffortEndpoint, chatgpt_pool, keeps_cache_on_effort_change};
use indexmap::IndexMap;
use serde::Serialize;

use crate::redact_provider_error;
use crate::secret_mask::mask_model;

/// Where the key of a provider comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ProviderKeySource {
    Command,
    Stored,
    Env,
    None,
}

/// A model of a provider as the screen lists it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderViewModel {
    #[serde(flatten)]
    pub model: ModelConfig,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub keeps_cache_on_effort_change: bool,
}

/// A provider as the screen shows it, without its secrets.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderView {
    pub id: String,
    pub name: String,
    pub protocol: ProtocolHint,
    pub base_url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key_env: Option<String>,
    pub api_key_set: bool,
    pub key_source: ProviderKeySource,
    pub headers_set: bool,
    pub headers_count: usize,
    pub auth_command_set: bool,
    /// Set when the provider is used through a signed-in account instead of a key.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sign_in: Option<SignIn>,
    pub models: IndexMap<String, ProviderViewModel>,
    pub active: bool,
}

/// The branch of the folder; empty when it is not in a repository.
pub fn git_branch(cwd: &Path) -> String {
    let output = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(cwd)
        .output();
    match output {
        Ok(output) if output.status.success() => {
            fl_base::strings::trim(&String::from_utf8_lossy(&output.stdout)).to_owned()
        }
        _ => String::new(),
    }
}

/// Why a provider cannot be used, for the user.
pub fn describe_provider_error(
    error: &Error,
    provider: &str,
    definition: Option<&ProviderConfig>,
) -> String {
    let message = match error.detail::<MissingKey>() {
        Some(missing) => format!(
            "Provider \"{provider}\" requires {}. Set the environment variable or enter an API key in Settings.",
            missing.env
        ),
        None => error.message.clone(),
    };
    redact_provider_error(&message, definition)
}

struct Unconfigured {
    model: String,
    failure: Error,
}

impl ModelProvider for Unconfigured {
    fn id(&self) -> &str {
        "unconfigured"
    }

    fn model(&self) -> &str {
        &self.model
    }

    fn stream(&self, _: ModelRequest, _: Abort, _: Option<OnRateLimit>) -> ModelStream {
        let failure = self.failure.clone();
        Box::pin(futures_util::stream::once(std::future::ready(Err(failure))))
    }
}

/// Stands in for a provider that could not be made: every request fails with the reason.
pub fn unconfigured_provider(failure: Error, model: &str) -> Arc<dyn ModelProvider> {
    Arc::new(Unconfigured {
        model: model.to_owned(),
        failure,
    })
}

fn key_source(definition: &ProviderConfig) -> ProviderKeySource {
    let stored = definition
        .api_key
        .as_ref()
        .is_some_and(|key| !key.is_empty());
    let env = definition
        .api_key_env
        .as_deref()
        .and_then(|name| std::env::var(name).ok());
    let auth = definition
        .auth
        .as_ref()
        .is_some_and(|auth| !auth.command.is_empty());
    match definition.sign_in {
        Some(_) if chatgpt_pool().signed_in() => ProviderKeySource::Stored,
        Some(_) => ProviderKeySource::None,
        None if env.is_some_and(|v| !fl_base::strings::trim(&v).is_empty()) => {
            ProviderKeySource::Env
        }
        None if auth => ProviderKeySource::Command,
        None if stored => ProviderKeySource::Stored,
        None => ProviderKeySource::None,
    }
}

fn protocol_url(definition: &ProviderConfig, protocol: ProtocolHint) -> &str {
    let urls = definition.protocol_base_urls.as_ref();
    let own = urls.and_then(|urls| match protocol {
        ProtocolHint::OpenaiChat => urls.openai_chat.as_deref(),
        ProtocolHint::OpenaiResponses => urls.openai_responses.as_deref(),
        ProtocolHint::AnthropicMessages => urls.anthropic_messages.as_deref(),
        ProtocolHint::Gemini => urls.gemini.as_deref(),
    });
    own.unwrap_or(&definition.base_url)
}

/// What the screen shows of one provider.
pub fn provider_view(
    id: &str,
    definition: &ProviderConfig,
    active: bool,
    active_model: &str,
) -> ProviderView {
    let key_source = key_source(definition);
    let mut models = definition.models.clone();
    if active && !models.contains_key(active_model) {
        let entry = ModelConfig {
            name: Some(format_model_name(active_model)),
            ..ModelConfig::default()
        };
        models.insert(active_model.to_owned(), entry);
    }
    let view = |(key, mut model): (String, ModelConfig)| {
        let protocol = model.protocol.unwrap_or(definition.protocol);
        let keeps = keeps_cache_on_effort_change(&EffortEndpoint {
            protocol,
            base_url: protocol_url(definition, protocol),
            model_id: model.api_id.as_deref().unwrap_or(&key),
            model: Some(&model),
            thinking: definition.thinking,
        });
        mask_model(&mut model);
        let entry = ProviderViewModel {
            model,
            keeps_cache_on_effort_change: keeps,
        };
        (key, entry)
    };
    ProviderView {
        id: id.to_owned(),
        name: definition
            .name
            .clone()
            .unwrap_or_else(|| format_model_name(id)),
        protocol: definition.protocol,
        base_url: definition.base_url.clone(),
        api_key_env: definition.api_key_env.clone(),
        api_key_set: key_source != ProviderKeySource::None,
        key_source,
        headers_set: !definition.headers.is_empty(),
        headers_count: definition.headers.len(),
        auth_command_set: definition
            .auth
            .as_ref()
            .is_some_and(|a| !a.command.is_empty()),
        sign_in: definition.sign_in,
        models: models.into_iter().map(view).collect(),
        active,
    }
}
