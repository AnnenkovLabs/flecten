//! Two providers behind one with failover: `primary` with the model `p-model`, and `backup`.

use std::sync::Arc;

use fl_base::error::Error;
use fl_base::{Abort, Result};
use fl_config::{FailoverConfig, FailoverTarget};
use fl_events::provider::{ModelEvent, ModelRequest};
use fl_ports::ModelProvider;
use fl_provider_wire::{
    FailoverOptions, FailoverProvider, FailoverTargets, Origin, ProviderError, TransportReason,
    build_failover_plan,
};

use crate::support::{Turns, collect, text};

pub fn target(provider: &str, model: &str) -> FailoverTarget {
    FailoverTarget {
        provider: provider.into(),
        model: model.into(),
    }
}

pub fn config(retry_budget: u64, failure_threshold: u64) -> FailoverConfig {
    FailoverConfig {
        providers: vec![target("backup", "b-model")],
        retry_budget: Some(retry_budget),
        failure_threshold: Some(failure_threshold),
        ..Default::default()
    }
}

/// `primary` with the model `p-model`, and `backup` when `config` says so. `backup` is blind.
pub fn failover(
    config: FailoverConfig,
    primary: &Arc<Turns>,
    backup: &Arc<Turns>,
) -> FailoverProvider {
    let providers = [Arc::clone(primary), Arc::clone(backup)];
    FailoverProvider::new(FailoverOptions {
        primary: target("primary", "p-model"),
        config: Some(config.clone()),
        targets: Arc::new(Lab { providers, config }),
        protection: None,
    })
}

struct Lab {
    providers: [Arc<Turns>; 2],
    config: FailoverConfig,
}

impl FailoverTargets for Lab {
    fn plan(&self, primary: &FailoverTarget) -> Vec<FailoverTarget> {
        build_failover_plan(primary, Some(&self.config), &[])
    }

    fn resolve(&self, target: &FailoverTarget) -> Result<Arc<dyn ModelProvider>> {
        match self
            .providers
            .iter()
            .find(|provider| provider.id == target.provider)
        {
            Some(provider) => Ok(provider.clone()),
            None => Err(Error::invalid("no such provider")),
        }
    }

    fn supports_images(&self, target: &FailoverTarget) -> bool {
        target.provider != "backup"
    }
}

pub fn request() -> ModelRequest {
    ModelRequest {
        model: "p-model".into(),
        ..Default::default()
    }
}

pub async fn ask(provider: &FailoverProvider, request: ModelRequest) -> Vec<Result<ModelEvent>> {
    collect(provider.stream(request, Abort::new(), None)).await
}

/// What a person sees: texts, routes and the error.
pub async fn story(provider: &FailoverProvider) -> Vec<String> {
    let show = |event| match event {
        Ok(ModelEvent::Text { delta }) => delta,
        Ok(ModelEvent::Route {
            provider,
            model,
            reason,
        }) => format!("{provider}/{model}: {reason}"),
        Ok(event) => format!("{event:?}"),
        Err(error) => format!("error: {error}"),
    };
    ask(provider, request())
        .await
        .into_iter()
        .map(show)
        .collect()
}

pub fn refusal(status: u16) -> ProviderError {
    ProviderError {
        status: Some(status),
        retryable: status == 429 || status >= 500,
        ..ProviderError::new(Origin::Transport(TransportReason::Http))
    }
}

pub fn failing(status: u16) -> Vec<Result<ModelEvent>> {
    vec![Err(refusal(status).error(format!("status {status}")))]
}

pub fn saying(delta: &str) -> Vec<Result<ModelEvent>> {
    vec![Ok(text(delta))]
}
