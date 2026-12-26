//! What an adapter of a protocol gets to work with.

use std::sync::Arc;

use fl_config::{ModelConfig, Protocol, ProviderConfig};
use fl_events::provider::ModelRequest;
use fl_ports::ModelProvider;
use reqwest::header::HeaderMap;

use crate::rate_limit::QuotaScope;
use crate::transport::ProviderFetch;

/// One configured provider, ready for requests.
#[derive(Clone)]
pub struct ProviderRuntime {
    pub provider_id: String,
    pub protocol: Protocol,
    pub base_url: String,
    pub api_key: Option<String>,
    /// The signed-in account of these requests; its encrypted reasoning opens nowhere else.
    pub account: Option<String>,
    pub headers: HeaderMap,
    pub fetch: Arc<dyn ProviderFetch>,
    pub config: Arc<ProviderConfig>,
}

impl ProviderRuntime {
    pub fn model_config(&self, id: &str) -> Option<&ModelConfig> {
        self.config.models.get(id)
    }

    /// The limits that a request counts against.
    pub fn quota_scope(&self, request: &ModelRequest) -> QuotaScope {
        let group = self
            .model_config(&request.model)
            .and_then(|model| model.quota_group.clone());
        QuotaScope {
            provider_id: self.provider_id.clone(),
            model: Some(
                request
                    .api_model
                    .clone()
                    .unwrap_or_else(|| request.model.clone()),
            ),
            group,
        }
    }
}

/// The provider and the model of a chat.
#[derive(Clone)]
pub struct ActiveProvider {
    pub id: String,
    pub protocol: Protocol,
    pub model: String,
    pub provider: Arc<dyn ModelProvider>,
}
