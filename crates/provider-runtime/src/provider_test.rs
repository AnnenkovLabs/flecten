//! One request that shows whether a provider and model can be reached.

use std::time::{Duration, Instant};

use fl_base::error::codes;
use fl_base::{Abort, BoxFuture, Error};
use fl_config::{HarnessConfig, ProviderConfig};
use fl_events::Message;
use fl_events::provider::{ModelEvent, ModelRequest};
use fl_provider_wire::{Origin, ProviderError};
use futures_util::StreamExt;
use indexmap::IndexMap;
use serde::Serialize;

use crate::registry::ProviderRegistry;

/// How a connection test ended.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderTestResult {
    pub ok: bool,
    pub message: String,
    pub latency_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
}

const TEST_TIMEOUT: Duration = Duration::from_secs(30);

/// The output limit of a check: at most 1024 tokens.
pub(crate) fn output_limit(definition: &ProviderConfig, model: &str) -> u64 {
    let limit = definition.models.get(model).and_then(|m| m.output);
    limit
        .filter(|limit| *limit > 0)
        .map_or(1024, |limit| limit.min(1024))
}

/// Settings with this provider alone and no fallbacks.
pub(crate) fn check_config(
    id: &str,
    definition: ProviderConfig,
    model: &str,
    max_tokens: u64,
) -> HarnessConfig {
    let mut config = fl_config::default_config();
    config.use_defaults = false;
    config.provider = id.to_owned();
    config.model = model.to_owned();
    config.providers = IndexMap::from([(id.to_owned(), definition)]);
    config.max_output_tokens = max_tokens;
    config.failover.enabled = false;
    config
}

fn error_kind(error: &Error) -> String {
    if let Some(detail) = ProviderError::of(error) {
        return match detail.origin {
            Origin::Transport(reason) => format!("transport_{}", reason.as_str()),
            Origin::Response(_) => "provider_stream".to_owned(),
            Origin::Stream(_) | Origin::Failover(_) | Origin::Output(_) => {
                "runtime_error".to_owned()
            }
        };
    }
    if error.detail::<fl_base::error::MissingKey>().is_some() {
        return "missing_api_key".to_owned();
    }
    match error.code {
        codes::PROVIDER_LIMIT => "provider_limit".to_owned(),
        codes::CANCELLED => "aborted".to_owned(),
        codes::INTERNAL => "runtime_error".to_owned(),
        code => code.as_str().to_owned(),
    }
}

impl ProviderRegistry {
    /// Sends "ping" and reports the answer or what stopped it. `provider_id` is `test` for an
    /// entry that is not saved yet.
    pub fn test_provider(
        &self,
        definition: &ProviderConfig,
        model: &str,
        provider_id: &str,
    ) -> BoxFuture<'static, ProviderTestResult> {
        let registry = self.clone();
        let id = provider_id.to_owned();
        let model = model.to_owned();
        let max_tokens = output_limit(definition, &model);
        let mut definition = definition.clone();
        let mut transport = definition.transport.take().unwrap_or_default();
        transport.retries.get_or_insert(1);
        definition.transport = Some(transport);
        Box::pin(async move {
            let started = Instant::now();
            let config = check_config(&id, definition, &model, max_tokens);
            let outcome = async {
                let active = registry.create_provider(&config, Some(&id))?;
                let request = ModelRequest {
                    model,
                    system: "Reply with the single word OK.".to_owned(),
                    messages: vec![Message::user("ping".to_owned())].into(),
                    max_tokens,
                    ..ModelRequest::default()
                };
                let reason = Error::new(codes::TIMEOUT, "test timed out");
                let signal = Abort::new().with_timeout_reason(TEST_TIMEOUT, reason);
                let mut events = active.provider.stream(request, signal, None);
                let mut text = String::new();
                while let Some(event) = events.next().await {
                    match event? {
                        ModelEvent::Text { delta } => text.push_str(&delta),
                        ModelEvent::Done { .. } => break,
                        _ => {}
                    }
                }
                Ok::<_, Error>(text)
            };
            let outcome = outcome.await;
            let latency_ms = started.elapsed().as_millis() as u64;
            match outcome {
                Ok(text) => {
                    let text = fl_base::strings::trim(&text);
                    let message = if text.is_empty() {
                        "connected".to_owned()
                    } else {
                        fl_base::utf16::head(text, 200).to_owned()
                    };
                    ProviderTestResult {
                        ok: true,
                        message,
                        latency_ms,
                        ..ProviderTestResult::default()
                    }
                }
                Err(error) => ProviderTestResult {
                    ok: false,
                    latency_ms,
                    error_kind: Some(error_kind(&error)),
                    status: ProviderError::of(&error).and_then(|detail| detail.status),
                    message: error.message,
                },
            }
        })
    }
}
