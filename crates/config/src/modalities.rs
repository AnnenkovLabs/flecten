//! What the active model accepts, and the limits and price that follow from the settings.

use fl_events::Usage;
use fl_proto::vision::can_describe_images;

use crate::schema::{ContextConfig, HarnessConfig, ModelConfig};

pub(crate) fn can_describe(model: &ModelConfig) -> bool {
    let modalities = model.modalities.as_ref();
    can_describe_images(
        model.vision,
        modalities.and_then(|m| m.input.as_deref()),
        modalities.and_then(|m| m.output.as_deref()),
    )
}

/// The configured definition of a model.
pub fn model_of<'a>(
    config: &'a HarnessConfig,
    provider: &str,
    model: &str,
) -> Option<&'a ModelConfig> {
    config.providers.get(provider)?.models.get(model)
}

fn active(config: &HarnessConfig) -> Option<&ModelConfig> {
    model_of(config, &config.provider, &config.model)
}

/// The context window of the active model.
pub fn context_window(config: &HarnessConfig) -> u64 {
    active(config)
        .and_then(|m| m.context)
        .unwrap_or(config.context.window)
}

/// The most output one reply of the active model may ask for.
pub fn max_output_tokens(config: &HarnessConfig) -> u64 {
    let provider = config.providers.get(&config.provider);
    let limits = [
        Some(config.max_output_tokens),
        active(config).and_then(|m| m.output),
        provider.and_then(|p| p.max_output_tokens),
    ];
    // shortcut: unknown models get 16K until catalog sync or custom limits name their output.
    let output = limits
        .into_iter()
        .flatten()
        .filter(|&v| v > 0)
        .min()
        .unwrap_or(16_384);
    output.min(context_window(config).saturating_sub(1).max(1))
}

/// The context settings with the active model's window.
pub fn model_context(config: &HarnessConfig) -> ContextConfig {
    let window = context_window(config);
    let reserve = config.context.reserve.min(window.saturating_sub(1));
    ContextConfig {
        window,
        reserve,
        ..config.context
    }
}

/// Input modalities of the active model; nothing when the model says nothing about them.
pub fn input_modalities(config: &HarnessConfig) -> Option<Vec<String>> {
    let model = active(config)?;
    let listed = model.modalities.as_ref().and_then(|m| m.input.as_ref());
    let mut inputs: Vec<String> = Vec::new();
    for name in listed.cloned().unwrap_or_else(|| vec!["text".to_owned()]) {
        if !inputs.contains(&name) {
            inputs.push(name);
        }
    }
    let flags = [
        ("image", model.vision),
        ("pdf", model.pdf),
        ("audio", model.audio),
    ];
    for (modality, enabled) in flags {
        match enabled {
            Some(true) if !inputs.iter().any(|i| i == modality) => inputs.push(modality.to_owned()),
            Some(false) => inputs.retain(|i| i != modality),
            _ => {}
        }
    }
    let known = listed.is_some_and(|l| !l.is_empty()) || flags.iter().any(|(_, f)| f.is_some());
    known.then_some(inputs)
}

/// The price of `usage` in USD, when the model or its variant names one.
pub fn cost_of(usage: &Usage, model: Option<&ModelConfig>, variant: Option<&str>) -> Option<f64> {
    let model = model?;
    let variant = variant.and_then(|id| model.variants.as_ref()?.get(id));
    let cost = variant.and_then(|v| v.cost).or(model.cost)?;
    let cached = usage.cached.min(usage.input);
    let cache_write = usage.cache_write.unwrap_or(0).min(usage.input - cached);
    let input = usage.input - cached - cache_write;
    let price = |tokens: u64, rate: f64| tokens as f64 / 1_000_000.0 * rate;
    Some(
        price(input, cost.input)
            + price(cached, cost.cache_read.unwrap_or(cost.input))
            + price(cache_write, cost.cache_write.unwrap_or(cost.input))
            + price(usage.output, cost.output),
    )
}
