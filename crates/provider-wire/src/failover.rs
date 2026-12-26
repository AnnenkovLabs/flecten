//! From a failing model to its fallbacks.

mod breaker;
mod images;
mod kind;
mod run;

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};

use fl_base::{Abort, Result};
use fl_config::{FailoverConfig, FailoverTarget};
use fl_events::provider::{ModelRequest, RequestPurpose};
use fl_ports::{ModelProvider, ModelStream, OnRateLimit, ProviderProtection};
use futures_util::{StreamExt, stream};

use crate::emit::model_stream;
use breaker::CircuitBreaker;

pub(crate) use kind::is_quota_code;
pub use kind::{failure_kind, provider_failure};

const DEFAULT_RETRY_BUDGET: u64 = 2;

/// The order in which models are asked: the primary one, the fallback models of its own provider,
/// then the targets of the settings. Each one stands there once.
pub fn build_failover_plan(
    primary: &FailoverTarget,
    config: Option<&FailoverConfig>,
    own_models: &[String],
) -> Vec<FailoverTarget> {
    let provider = &primary.provider;
    let own = own_models.iter().map(|model| FailoverTarget {
        provider: provider.clone(),
        model: model.clone(),
    });
    let others = config
        .map(|config| config.providers.clone())
        .unwrap_or_default();
    let mut plan: Vec<FailoverTarget> = [primary.clone()]
        .into_iter()
        .chain(own)
        .chain(others)
        .collect();
    if config.is_some_and(|config| !config.enabled) {
        plan.truncate(1);
    }
    let mut seen = HashSet::new();
    plan.retain(|target| seen.insert((target.provider.clone(), target.model.clone())));
    plan
}

/// What a provider with fallbacks asks about its targets.
pub trait FailoverTargets: Send + Sync {
    /// The targets for a primary one, itself first: see `build_failover_plan`.
    fn plan(&self, primary: &FailoverTarget) -> Vec<FailoverTarget>;

    /// The provider of a target. One that cannot be made counts as a failed target.
    fn resolve(&self, target: &FailoverTarget) -> Result<Arc<dyn ModelProvider>>;

    fn supports_images(&self, target: &FailoverTarget) -> bool;
}

/// How a provider with fallbacks finds its way.
pub struct FailoverOptions {
    pub primary: FailoverTarget,
    pub config: Option<FailoverConfig>,
    pub targets: Arc<dyn FailoverTargets>,
    /// Set when the traffic of any target is protected.
    pub protection: Option<Arc<dyn ProviderProtection>>,
}

/// A provider that asks the next model when one fails before its answer has begun.
pub struct FailoverProvider(Arc<Shared>);

struct Shared {
    options: FailoverOptions,
    breaker: CircuitBreaker,
    /// Retries that are left until the primary model answers again.
    budget: Mutex<u64>,
    last_used: Mutex<Option<FailoverTarget>>,
}

impl Shared {
    fn full_budget(&self) -> u64 {
        let config = self.options.config.as_ref();
        config
            .and_then(|config| config.retry_budget)
            .unwrap_or(DEFAULT_RETRY_BUDGET)
    }

    fn refill_budget(&self) {
        *self.budget.lock().unwrap_or_else(PoisonError::into_inner) = self.full_budget();
    }

    fn spend_retry(&self) -> bool {
        let mut budget = self.budget.lock().unwrap_or_else(PoisonError::into_inner);
        let left = budget.checked_sub(1);
        *budget = left.unwrap_or(0);
        left.is_some()
    }

    fn set_last_used(&self, target: &FailoverTarget) {
        *self
            .last_used
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(target.clone());
    }
}

impl FailoverProvider {
    pub fn new(options: FailoverOptions) -> Self {
        let config = options.config.as_ref();
        let breaker = CircuitBreaker::new(
            config.and_then(|config| config.failure_threshold),
            config.and_then(|config| config.cooldown_ms),
        );
        let shared = Shared {
            options,
            breaker,
            budget: Mutex::default(),
            last_used: Mutex::default(),
        };
        shared.refill_budget();
        Self(Arc::new(shared))
    }
}

impl ModelProvider for FailoverProvider {
    fn id(&self) -> &str {
        &self.0.options.primary.provider
    }

    fn model(&self) -> &str {
        &self.0.options.primary.model
    }

    fn protection(&self) -> Option<&Arc<dyn ProviderProtection>> {
        self.0.options.protection.as_ref()
    }

    fn last_used(&self) -> Option<(String, String)> {
        let last = self
            .0
            .last_used
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        last.clone().map(|target| (target.provider, target.model))
    }

    fn stream(
        &self,
        request: ModelRequest,
        signal: Abort,
        on_rate_limit: Option<OnRateLimit>,
    ) -> ModelStream {
        let primary = FailoverTarget {
            provider: self.0.options.primary.provider.clone(),
            model: request.model.clone(),
        };
        // A progress request must not change the route, the circuits or the budget of the answer.
        if request.purpose == Some(RequestPurpose::Progress) {
            return match self.0.options.targets.resolve(&primary) {
                Ok(provider) => provider.stream(request, signal, None),
                Err(error) => stream::iter([Err(error)]).boxed(),
            };
        }
        let route = run::Route {
            shared: Arc::clone(&self.0),
            has_images: images::has_images(&request),
            primary,
            request,
            signal,
            on_rate_limit,
            reason: None,
        };
        model_stream(Box::new(move |events| Box::pin(route.run(events))))
    }
}
