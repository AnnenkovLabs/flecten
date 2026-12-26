//! Builds the model provider of a chat from the settings.

mod auth;
mod failover;
mod protect;
mod single;

use std::sync::Arc;

use fl_base::Result;
use fl_config::{HarnessConfig, ProviderConfig};
use fl_ports::ProviderProtection;
use fl_provider_protocols::{Warn, default_warn};
use fl_provider_wire::ActiveProvider;
use serde::Serialize;

use crate::chatgpt::{ChatGptPool, chatgpt_pool};
use single::Single;

pub use auth::{invalidate_provider_authorization, resolve_api_key};

/// Makes the protection of secrets for the settings of one provider tree.
pub type ProtectionFactory =
    Arc<dyn Fn(&HarnessConfig) -> Arc<dyn ProviderProtection> + Send + Sync>;

/// What building a provider needs besides the settings. Clones share it.
#[derive(Clone)]
pub struct ProviderRegistry {
    protection: ProtectionFactory,
    pool: ChatGptPool,
    warn: Warn,
}

impl ProviderRegistry {
    /// A registry over the ChatGPT accounts of this process.
    pub fn new(protection: ProtectionFactory) -> Self {
        Self {
            protection,
            pool: chatgpt_pool().clone(),
            warn: default_warn(),
        }
    }

    /// The same registry with other ChatGPT accounts.
    pub fn with_pool(self, pool: ChatGptPool) -> Self {
        Self { pool, ..self }
    }

    /// The same registry reporting what a provider cannot take to `warn`.
    pub fn with_warn(self, warn: Warn) -> Self {
        Self { warn, ..self }
    }

    fn single(
        &self,
        config: &HarnessConfig,
        id: &str,
        protection: &mut Option<Arc<dyn ProviderProtection>>,
    ) -> Result<Single> {
        let definition = fl_config::provider_config(config, id)?;
        let is_protected = definition.protection.as_ref().is_some_and(|p| p.enabled);
        let protection = is_protected
            .then(|| Arc::clone(protection.get_or_insert_with(|| (self.protection)(config))));
        Single::new(config, id, definition, protection, self)
    }

    /// The provider `provider_id`, or the chosen one of the settings, with its fallbacks.
    pub fn create_provider(
        &self,
        config: &HarnessConfig,
        provider_id: Option<&str>,
    ) -> Result<ActiveProvider> {
        let id = provider_id.unwrap_or(&config.provider);
        let mut protection = None;
        let primary = self.single(config, id, &mut protection)?;
        let definition = primary.definition();
        let protocol = definition.protocol;
        let has_fallback = failover::has_fallback(config, definition);
        let mut provider: Arc<dyn fl_ports::ModelProvider> = Arc::new(primary.clone());
        if has_fallback {
            provider = failover::wrap(self, config, primary, protection)?;
        }
        Ok(ActiveProvider {
            id: id.to_owned(),
            protocol,
            model: config.model.clone(),
            provider,
        })
    }
}

/// One provider of the settings, as a list shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderListing {
    pub id: String,
    pub protocol: String,
    pub base_url: String,
    pub active: bool,
}

/// Every configured provider in the order of the settings.
pub fn list_providers(config: &HarnessConfig) -> Vec<ProviderListing> {
    let listing = |(id, definition): (&String, &ProviderConfig)| ProviderListing {
        id: id.clone(),
        protocol: definition.protocol.as_str().to_owned(),
        base_url: definition.base_url.clone(),
        active: *id == config.provider,
    };
    config.providers.iter().map(listing).collect()
}
