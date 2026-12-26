//! The translation settings of the runs. One bounded cache is shared; the language belongs to
//! each run.

use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use fl_base::{Abort, Error, Result};
use fl_config::{HarnessConfig, ProviderTransportConfig, TransportConfig, max_output_tokens};
use fl_events::provider::ModelRequest;
use fl_ports::{LanguageOptions, ModelProvider, ModelStream, OnRateLimit, Translator};
use fl_proto::reasoning_effort::ReasoningEffort;

use crate::MakeProvider;
use crate::config::usage_price;

/// Makes the translator over a provider, with the time and tokens one request may take.
pub type MakeTranslator =
    Arc<dyn Fn(Arc<dyn ModelProvider>, u64, u64) -> Arc<dyn Translator> + Send + Sync>;

/// Builds its provider at the first request, so a chat that never translates needs no key.
struct Deferred {
    config: Arc<HarnessConfig>,
    make: MakeProvider,
    built: OnceLock<Arc<dyn ModelProvider>>,
}

impl ModelProvider for Deferred {
    fn id(&self) -> &str {
        "translation"
    }

    fn model(&self) -> &str {
        &self.config.model
    }

    fn stream(
        &self,
        request: ModelRequest,
        signal: Abort,
        on_rate_limit: Option<OnRateLimit>,
    ) -> ModelStream {
        let provider = match self.built.get() {
            Some(provider) => provider,
            None => match (self.make)(&self.config, None) {
                Ok(provider) => self.built.get_or_init(|| provider),
                Err(error) => return Box::pin(futures_util::stream::iter([Err(error)])),
            },
        };
        provider.stream(request, signal, on_rate_limit)
    }
}

/// The translation of the runs of a workspace.
pub struct Translation {
    make: MakeProvider,
    client: MakeTranslator,
    last: Mutex<Option<(String, LanguageOptions)>>,
}

impl Translation {
    pub fn new(make: MakeProvider, client: MakeTranslator) -> Self {
        Self {
            make,
            client,
            last: Mutex::new(None),
        }
    }

    /// What a run translates with; nothing when translation is off.
    pub fn options(&self, config: &HarnessConfig) -> Result<Option<LanguageOptions>> {
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(selected) = config
            .translation
            .as_ref()
            .filter(|selected| selected.enabled)
        else {
            *last = None;
            return Ok(None);
        };
        let definition = config.providers.get(&selected.provider);
        let signature = serde_json::to_string(&(selected, definition, &config.transport))?;
        if let Some((known, options)) = last.as_ref()
            && *known == signature
        {
            return Ok(Some(options.clone()));
        }
        let mut definition = definition
            .ok_or_else(|| Error::invalid("Translation provider is not configured"))?
            .clone();
        let timeout = selected.timeout_ms;
        definition.transport = Some(ProviderTransportConfig {
            timeout_ms: Some(timeout),
            idle_timeout_ms: Some(timeout),
            retries: Some(0),
        });
        let mut target = config.clone();
        target.provider.clone_from(&selected.provider);
        target.model.clone_from(&selected.model);
        target.variant = None;
        target
            .providers
            .insert(selected.provider.clone(), definition);
        target.transport = TransportConfig {
            timeout_ms: timeout,
            idle_timeout_ms: timeout,
            retries: 0,
        };
        target.reasoning = Some(ReasoningEffort::None);
        target.failover.enabled = false;
        target.failover.providers.clear();
        let price = usage_price(&target);
        let tokens = max_output_tokens(&target);
        let provider = Arc::new(Deferred {
            config: Arc::new(target),
            make: self.make.clone(),
            built: OnceLock::new(),
        });
        let options = LanguageOptions {
            client: (self.client)(provider, timeout, tokens),
            language: selected.language.clone(),
            price,
            provider_id: selected.provider.clone(),
        };
        *last = Some((signature, options.clone()));
        Ok(Some(options))
    }
}
