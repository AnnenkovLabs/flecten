//! One provider of the settings: every request is routed by its model and sent with the key of
//! that moment.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use fl_base::{Abort, Result};
use fl_config::{HarnessConfig, Protocol, ProviderConfig, ProviderTransportConfig, SignIn};
use fl_events::provider::ModelRequest;
use fl_ports::{ModelProvider, ModelStream, OnRateLimit, ProviderProtection, without_used_secrets};
use fl_provider_protocols::{
    Warn, create_anthropic, create_gemini, create_openai_chat, create_openai_responses,
};
use fl_provider_wire::{
    AttemptTarget, HeaderMap, HttpErrors, ProviderFetch, ProviderFetchOptions, ProviderRuntime,
    clear_provider_rate_limits, create_provider_fetch, merge_headers, provider_attempt,
};
use futures_util::{StreamExt, stream};

use super::auth::Reauthorize;
use super::protect::protect_config;
use super::{ProviderRegistry, resolve_api_key};
use crate::chatgpt::{ChatGptPool, chatgpt_stream};
use crate::image::{MAX_INLINE_IMAGES, scale_request_images};

#[derive(Default)]
struct Keyed {
    api_key: Option<String>,
    config: Arc<ProviderConfig>,
    adapters: Vec<(Protocol, Arc<dyn ModelProvider>)>,
}

struct Inner {
    id: String,
    model: String,
    definition: ProviderConfig,
    /// The settings with the timeouts that apply.
    effective: ProviderConfig,
    protection: Option<Arc<dyn ProviderProtection>>,
    headers: HeaderMap,
    fetch: Arc<dyn ProviderFetch>,
    keyed: Mutex<Keyed>,
    pool: ChatGptPool,
    warn: Warn,
}

/// The provider of one entry of the settings.
#[derive(Clone)]
pub(super) struct Single(Arc<Inner>);

/// The timeouts and retries of a provider over those of the settings.
fn transport_of(config: &HarnessConfig, definition: &ProviderConfig) -> ProviderTransportConfig {
    let own = definition.transport.clone().unwrap_or_default();
    let common = config.transport;
    let timeout = definition
        .transport_timeout_ms
        .or(own.timeout_ms)
        .unwrap_or(common.timeout_ms);
    let idle = own.idle_timeout_ms.unwrap_or_else(|| {
        definition
            .transport_timeout_ms
            .map_or(common.idle_timeout_ms, |ms| ms.max(common.idle_timeout_ms))
    });
    ProviderTransportConfig {
        timeout_ms: Some(timeout),
        idle_timeout_ms: Some(idle),
        retries: Some(own.retries.unwrap_or(common.retries)),
    }
}

fn configured(
    vault: Option<&Arc<dyn ProviderProtection>>,
    config: &ProviderConfig,
) -> Arc<ProviderConfig> {
    Arc::new(match vault {
        Some(protection) => protect_config(config.clone(), protection.vault()),
        None => config.clone(),
    })
}

impl Single {
    pub(super) fn new(
        config: &HarnessConfig,
        id: &str,
        definition: &ProviderConfig,
        protection: Option<Arc<dyn ProviderProtection>>,
        registry: &ProviderRegistry,
    ) -> Result<Self> {
        let api_key = resolve_api_key(id, definition)?;
        if let (Some(protection), Some(key)) = (&protection, &api_key) {
            protection.vault().seed(std::slice::from_ref(key));
        }
        let transport = transport_of(config, definition);
        let mut headers = HeaderMap::new();
        merge_headers(&mut headers, &definition.headers)?;
        let wait = |ms: Option<u64>| ms.filter(|ms| *ms > 0).map(Duration::from_millis);
        let fetch = create_provider_fetch(ProviderFetchOptions {
            http_errors: HttpErrors::Answer,
            headers: headers.clone(),
            proxy: definition.proxy.clone(),
            timeout: wait(transport.timeout_ms),
            idle_timeout: wait(transport.idle_timeout_ms),
        })?;
        let fetch: Arc<dyn ProviderFetch> = match &definition.auth {
            Some(_) => Arc::new(Reauthorize {
                base: fetch,
                name: id.to_owned(),
            }),
            None => fetch,
        };
        if definition.sign_in == Some(SignIn::Chatgpt) {
            registry.pool.use_proxy(definition.proxy.clone());
        }
        let effective = ProviderConfig {
            transport: Some(transport),
            ..definition.clone()
        };
        let keyed = Keyed {
            api_key,
            config: configured(protection.as_ref(), &effective),
            adapters: Vec::new(),
        };
        Ok(Self(Arc::new(Inner {
            id: id.to_owned(),
            model: config.model.clone(),
            definition: definition.clone(),
            effective,
            protection,
            headers,
            fetch,
            keyed: Mutex::new(keyed),
            pool: registry.pool.clone(),
            warn: Arc::clone(&registry.warn),
        })))
    }

    pub(super) fn definition(&self) -> &ProviderConfig {
        &self.0.definition
    }
}

impl Inner {
    /// The runtime of one protocol with the current key.
    fn runtime(&self, keyed: &Keyed, protocol: Protocol) -> ProviderRuntime {
        let urls = self.definition.protocol_base_urls.as_ref();
        let own = urls.and_then(|urls| match protocol {
            Protocol::OpenaiChat => urls.openai_chat.clone(),
            Protocol::OpenaiResponses => urls.openai_responses.clone(),
            Protocol::AnthropicMessages => urls.anthropic_messages.clone(),
            Protocol::Gemini => urls.gemini.clone(),
        });
        ProviderRuntime {
            provider_id: self.id.clone(),
            protocol,
            base_url: own.unwrap_or_else(|| self.definition.base_url.clone()),
            api_key: keyed.api_key.clone(),
            account: None,
            headers: self.headers.clone(),
            fetch: Arc::clone(&self.fetch),
            config: Arc::clone(&keyed.config),
        }
    }

    fn adapter(&self, keyed: &mut Keyed, protocol: Protocol) -> Arc<dyn ModelProvider> {
        if let Some((_, adapter)) = keyed.adapters.iter().find(|(p, _)| *p == protocol) {
            return Arc::clone(adapter);
        }
        let runtime = self.runtime(keyed, protocol);
        let warn = Arc::clone(&self.warn);
        let adapter = match protocol {
            Protocol::OpenaiChat => create_openai_chat(runtime, warn),
            Protocol::OpenaiResponses => create_openai_responses(runtime, warn),
            Protocol::AnthropicMessages => create_anthropic(runtime),
            Protocol::Gemini => create_gemini(runtime),
        };
        keyed.adapters.push((protocol, Arc::clone(&adapter)));
        adapter
    }

    /// The key as it is now; a changed one drops the limits and adapters of the old one.
    async fn current_key(self: &Arc<Self>) -> Result<()> {
        let inner = Arc::clone(self);
        let resolve = move || resolve_api_key(&inner.id, &inner.definition);
        let key = if self.definition.auth.is_some() {
            fl_base::task::blocking("provider auth command", Box::new(resolve)).await?
        } else {
            resolve()?
        };
        let mut keyed = self.keyed.lock().unwrap_or_else(PoisonError::into_inner);
        if key == keyed.api_key {
            return Ok(());
        }
        clear_provider_rate_limits(&self.id);
        if let (Some(protection), Some(key)) = (&self.protection, &key) {
            protection.vault().seed(std::slice::from_ref(key));
        }
        keyed.api_key = key;
        keyed.config = configured(self.protection.as_ref(), &self.effective);
        keyed.adapters.clear();
        Ok(())
    }

    async fn start(
        self: Arc<Self>,
        mut request: ModelRequest,
        signal: Abort,
        on_rate_limit: Option<OnRateLimit>,
    ) -> Result<ModelStream> {
        self.current_key().await?;
        let model = self.definition.models.get(&request.model);
        let sign_in = self.definition.sign_in;
        // The ChatGPT backend speaks Responses only.
        let protocol = if sign_in.is_some() {
            Protocol::OpenaiResponses
        } else {
            model
                .and_then(|model| model.protocol)
                .unwrap_or(self.definition.protocol)
        };
        let requested = request.model.clone();
        request.api_model.get_or_insert_with(|| {
            model
                .and_then(|model| model.api_id.clone())
                .unwrap_or_else(|| requested.clone())
        });
        let variant = request
            .variant
            .as_ref()
            .and_then(|name| model?.variants.as_ref()?.get(name));
        if let Some(variant) = variant {
            request.reasoning = variant.reasoning.or(request.reasoning);
            request.temperature = variant.temperature.or(request.temperature);
            if let Some(limit) = variant.max_output_tokens {
                request.max_tokens = request.max_tokens.min(limit);
                request.unforced_max_tokens =
                    request.unforced_max_tokens.map(|tokens| tokens.min(limit));
            }
        }
        if model.is_some_and(|model| model.tools == Some(false)) {
            request.tools = Arc::default();
            request.deferred_tools = Some(Vec::new());
        }
        let has_images = request.messages.iter().any(|message| {
            message
                .as_user()
                .is_some_and(|user| user.images.as_ref().is_some_and(|i| !i.is_empty()))
        });
        let scale = move || scale_request_images(request, protocol, MAX_INLINE_IMAGES);
        // Decoding a large picture takes long enough to leave the runtime's own threads.
        let mut request = if has_images {
            fl_base::task::blocking("image scaling", Box::new(scale)).await?
        } else {
            scale()?
        };
        if let Some(protection) = &self.protection {
            request = protection.request(request);
        }
        request = without_used_secrets(request);
        let checked = self.protection.as_ref().map(|_| request.clone());
        let answer = {
            let mut keyed = self.keyed.lock().unwrap_or_else(PoisonError::into_inner);
            if sign_in == Some(SignIn::Chatgpt) {
                let base = self.runtime(&keyed, self.definition.protocol);
                chatgpt_stream(
                    self.pool.clone(),
                    base,
                    Arc::clone(&self.warn),
                    request,
                    signal.clone(),
                    on_rate_limit,
                )
            } else {
                let adapter = self.adapter(&mut keyed, protocol);
                adapter.stream(request, signal.clone(), on_rate_limit)
            }
        };
        let answer = match (&self.protection, &checked) {
            (Some(protection), Some(request)) => protection.events(answer, request),
            _ => answer,
        };
        let target = AttemptTarget {
            provider: self.id.clone(),
            model: requested,
            protocol: protocol.as_str().to_owned(),
        };
        Ok(provider_attempt(answer, target, signal))
    }
}

impl ModelProvider for Single {
    fn id(&self) -> &str {
        &self.0.id
    }

    fn model(&self) -> &str {
        &self.0.model
    }

    fn protection(&self) -> Option<&Arc<dyn ProviderProtection>> {
        self.0.protection.as_ref()
    }

    fn stream(
        &self,
        request: ModelRequest,
        signal: Abort,
        on_rate_limit: Option<OnRateLimit>,
    ) -> ModelStream {
        let start = Arc::clone(&self.0).start(request, signal, on_rate_limit);
        stream::once(start)
            .flat_map(|started| started.unwrap_or_else(|error| stream::iter([Err(error)]).boxed()))
            .boxed()
    }
}
