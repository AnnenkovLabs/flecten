//! What the active model accepts, and the limits and price that follow from the settings.

use fl_events::Usage;
use fl_proto::vision::can_describe_images;

use crate::schema::{ContextConfig, HarnessConfig, ModelConfig, PromptCacheTtl};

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
        ("video", model.video),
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
    let cost = variant
        .and_then(|v| v.cost.as_ref())
        .or(model.cost.as_ref())?;
    // The dearest tier the request reaches prices all of it.
    let reached = cost.tiers.iter().filter(|tier| usage.input > tier.above);
    let (input_rate, output_rate, cache_read, cache_write_rate) =
        match reached.max_by_key(|tier| tier.above) {
            Some(tier) => (tier.input, tier.output, tier.cache_read, tier.cache_write),
            None => (cost.input, cost.output, cost.cache_read, cost.cache_write),
        };
    let cached = usage.cached.min(usage.input);
    let cache_write = usage.cache_write.unwrap_or(0).min(usage.input - cached);
    let input = usage.input - cached - cache_write;
    let price = |tokens: u64, rate: f64| tokens as f64 / 1_000_000.0 * rate;
    Some(
        price(input, input_rate)
            + price(cached, cache_read.unwrap_or(input_rate))
            + price(cache_write, cache_write_rate.unwrap_or(input_rate))
            + price(usage.output, output_rate),
    )
}

/// The model with the prices its requests really pay: Claude bills a cache write that lives an
/// hour at twice the input price, and catalogs list the five minute one.
pub fn priced_model(config: &HarnessConfig, provider: &str, model: &str) -> Option<ModelConfig> {
    let mut priced = model_of(config, provider, model)?.clone();
    let settings = config.providers.get(provider)?;
    let compat = priced.compat.as_ref();
    let ttl = compat
        .and_then(|compat| compat.prompt_cache_ttl)
        .or(settings.prompt_cache_ttl);
    if ttl != Some(PromptCacheTtl::OneHour)
        || priced.protocol.unwrap_or(settings.protocol) != crate::Protocol::AnthropicMessages
    {
        return Some(priced);
    }
    let variants = priced.variants.iter_mut().flat_map(|all| all.values_mut());
    let costs = variants.filter_map(|variant| variant.cost.as_mut());
    for cost in costs.chain(priced.cost.as_mut()) {
        cost.cache_write = Some(2.0 * cost.input);
        for tier in &mut cost.tiers {
            tier.cache_write = Some(2.0 * tier.input);
        }
    }
    Some(priced)
}

/// None means that the protocol accepts every recording format.
pub fn audio_types(config: &HarnessConfig) -> Option<Vec<String>> {
    use crate::Protocol;
    let types: &[&str] = match active(config)
        .and_then(|model| model.protocol)
        .unwrap_or(config.providers.get(&config.provider)?.protocol)
    {
        Protocol::OpenaiChat => &["audio/wav", "audio/mpeg"],
        Protocol::OpenaiResponses => &[
            "audio/wav",
            "audio/mpeg",
            "audio/mp4",
            "audio/webm",
            "audio/ogg",
        ],
        Protocol::Gemini => return None,
        Protocol::AnthropicMessages => &[],
    };
    Some(types.iter().map(|name| (*name).into()).collect())
}
