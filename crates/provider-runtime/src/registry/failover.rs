//! The provider with its fallbacks.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use fl_base::Result;
use fl_config::{FailoverTarget, HarnessConfig, ModelConfig, ProviderConfig};
use fl_ports::{ModelProvider, ProviderProtection};
use fl_provider_wire::{FailoverOptions, FailoverProvider, FailoverTargets, build_failover_plan};

use super::ProviderRegistry;
use super::single::Single;

fn fallback_models(list: Option<&Vec<String>>) -> impl Iterator<Item = String> {
    let models = list.into_iter().flatten();
    models.filter(|model| !model.is_empty()).cloned()
}

pub(super) fn has_fallback(config: &HarnessConfig, definition: &ProviderConfig) -> bool {
    if !config.failover.enabled {
        return false;
    }
    !config.failover.providers.is_empty()
        || fallback_models(definition.failover_models.as_ref())
            .next()
            .is_some()
        || definition.models.values().any(|model| {
            fallback_models(model.failover_models.as_ref())
                .next()
                .is_some()
        })
}

fn sees_images(model: &ModelConfig) -> bool {
    if let Some(vision) = model.vision {
        return vision;
    }
    let listed = model.modalities.as_ref().and_then(|m| m.input.as_ref());
    listed.is_none_or(|kinds| kinds.is_empty() || kinds.iter().any(|kind| kind == "image"))
}

struct Targets {
    registry: ProviderRegistry,
    config: HarnessConfig,
    primary: Single,
    protection: Mutex<Option<Arc<dyn ProviderProtection>>>,
    others: Mutex<HashMap<String, Single>>,
}

impl FailoverTargets for Targets {
    fn plan(&self, primary: &FailoverTarget) -> Vec<FailoverTarget> {
        let definition = self.primary.definition();
        let model = definition.models.get(&primary.model);
        let own: Vec<String> = fallback_models(definition.failover_models.as_ref())
            .chain(fallback_models(
                model.and_then(|model| model.failover_models.as_ref()),
            ))
            .collect();
        build_failover_plan(primary, Some(&self.config.failover), &own)
    }

    fn resolve(&self, target: &FailoverTarget) -> Result<Arc<dyn ModelProvider>> {
        if target.provider == ModelProvider::id(&self.primary) {
            return Ok(Arc::new(self.primary.clone()));
        }
        let mut others = self.others.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(known) = others.get(&target.provider) {
            return Ok(Arc::new(known.clone()));
        }
        let mut protection = self
            .protection
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let made = self
            .registry
            .single(&self.config, &target.provider, &mut protection)?;
        others.insert(target.provider.clone(), made.clone());
        Ok(Arc::new(made))
    }

    fn supports_images(&self, target: &FailoverTarget) -> bool {
        let provider = self.config.providers.get(&target.provider);
        let model = provider.and_then(|provider| provider.models.get(&target.model));
        model.is_none_or(sees_images)
    }
}

/// `primary` behind the failover of the settings.
pub(super) fn wrap(
    registry: &ProviderRegistry,
    config: &HarnessConfig,
    primary: Single,
    mut protection: Option<Arc<dyn ProviderProtection>>,
) -> Result<Arc<dyn ModelProvider>> {
    let id = ModelProvider::id(&primary).to_owned();
    // The loop restores tool arguments once, so one protection stands for every target.
    let definition = primary.definition();
    let is_protected = |provider: &str| {
        let provider = config.providers.get(provider);
        provider.is_some_and(|p| p.protection.as_ref().is_some_and(|p| p.enabled))
    };
    let any_protected = config
        .failover
        .providers
        .iter()
        .any(|target| is_protected(&target.provider));
    let shared = if any_protected || definition.protection.as_ref().is_some_and(|p| p.enabled) {
        Some(Arc::clone(
            protection.get_or_insert_with(|| (registry.protection)(config)),
        ))
    } else {
        None
    };
    let options = FailoverOptions {
        primary: FailoverTarget {
            provider: id,
            model: config.model.clone(),
        },
        config: Some(config.failover.clone()),
        protection: shared,
        targets: Arc::new(Targets {
            registry: registry.clone(),
            config: config.clone(),
            primary,
            protection: Mutex::new(protection),
            others: Mutex::default(),
        }),
    };
    Ok(Arc::new(FailoverProvider::new(options)))
}
