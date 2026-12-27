use std::collections::HashMap;

use fl_proto::check::{ensure, join, len, opt_len, opt_trimmed, range, strings};
use fl_proto::{Issue, Validate};

use super::{Check, int};
use crate::schema::{ModelConfig, ModelCost, ProviderConfig, StructuredOutput};

const ANY: usize = usize::MAX;
const TEN_MINUTES: u64 = 600_000;

pub(crate) fn provider(config: &mut ProviderConfig, path: &str) -> Check {
    len(&config.base_url, 1, ANY, path, "baseUrl")?;
    for (value, key) in [
        (&config.proxy, "proxy"),
        (&config.api_key_env, "apiKeyEnv"),
        (&config.api_key, "apiKey"),
        (&config.name, "name"),
        (&config.prompt_cache_key, "promptCacheKey"),
    ] {
        opt_len(value, 1, ANY, path, key)?;
    }
    if let Some(urls) = &config.protocol_base_urls {
        for (value, key) in [
            (&urls.openai_chat, "openai-chat"),
            (&urls.openai_responses, "openai-responses"),
            (&urls.anthropic_messages, "anthropic-messages"),
            (&urls.gemini, "gemini"),
        ] {
            opt_len(value, 1, ANY, &join(path, "protocolBaseUrls"), key)?;
        }
    }
    config.protection.validate(&join(path, "protection"))?;
    int(
        config.transport_timeout_ms,
        1,
        TEN_MINUTES,
        path,
        "transportTimeoutMs",
    )?;
    if let Some(transport) = &config.transport {
        let path = join(path, "transport");
        int(transport.timeout_ms, 1, TEN_MINUTES, &path, "timeoutMs")?;
        int(
            transport.idle_timeout_ms,
            1,
            TEN_MINUTES,
            &path,
            "idleTimeoutMs",
        )?;
        int(transport.retries, 0, 10, &path, "retries")?;
    }
    if let Some(models) = &config.failover_models {
        strings(models, 16, 1, ANY, path, "failoverModels")?;
    }
    int(
        config.max_output_tokens,
        1,
        u64::MAX,
        path,
        "maxOutputTokens",
    )?;
    if let Some(auth) = &config.auth {
        let path = join(path, "auth");
        len(&auth.command, 1, ANY, &path, "command")?;
        int(auth.timeout_ms, 1, u64::MAX, &path, "timeoutMs")?;
        int(
            auth.refresh_interval_ms,
            1,
            u64::MAX,
            &path,
            "refreshIntervalMs",
        )?;
    }
    models(config, path)
}

fn models(config: &mut ProviderConfig, path: &str) -> Check {
    let models_path = join(path, "models");
    let key = |id: &str| fl_base::strings::trim(id).to_lowercase();
    let mut ids: HashMap<String, &str> = HashMap::new();
    let mut api_ids: HashMap<String, &str> = HashMap::new();
    for (id, entry) in &mut config.models {
        let at = join(&models_path, id);
        model(entry, &at)?;
        limits(entry, &at)?;
        if let Some(previous) = ids.insert(key(id), id) {
            let message = format!("duplicate model id \"{id}\" (also \"{previous}\")");
            return Err(Issue::at(&models_path, id, message));
        }
        if let Some(api_id) = &entry.api_id
            && let Some(previous) = api_ids.insert(key(api_id), id)
        {
            let message = format!("duplicate apiId \"{api_id}\" (also used by \"{previous}\")");
            return Err(Issue::at(&at, "apiId", message));
        }
    }
    for (id, entry) in config.model_metadata_baseline.iter_mut().flatten() {
        model(entry, &join(&join(path, "modelMetadataBaseline"), id))?;
    }
    Ok(())
}

fn limits(model: &ModelConfig, path: &str) -> Check {
    for (value, key) in [(model.output, "output"), (model.input, "input")] {
        if let (Some(limit), Some(context)) = (value, model.context) {
            let message = format!("{key} limit {limit} exceeds context window {context}");
            ensure(limit <= context, path, key, &message)?;
        }
    }
    Ok(())
}

fn cost(cost: &Option<ModelCost>, path: &str) -> Check {
    let Some(cost) = cost else { return Ok(()) };
    let base = [
        (Some(cost.input), "input"),
        (Some(cost.output), "output"),
        (cost.cache_read, "cacheRead"),
        (cost.cache_write, "cacheWrite"),
    ];
    let tiers = cost.tiers.iter().flat_map(|tier| {
        [
            (Some(tier.input), "tiers.input"),
            (Some(tier.output), "tiers.output"),
            (tier.cache_read, "tiers.cacheRead"),
            (tier.cache_write, "tiers.cacheWrite"),
        ]
    });
    for (value, key) in base.into_iter().chain(tiers) {
        if let Some(value) = value {
            range(value, 0.0, f64::MAX, &join(path, "cost"), key)?;
        }
    }
    Ok(())
}

fn model(model: &mut ModelConfig, path: &str) -> Check {
    for (value, key) in [(&model.name, "name"), (&model.api_id, "apiId")] {
        opt_len(value, 1, ANY, path, key)?;
    }
    opt_trimmed(&mut model.quota_group, 1, 256, path, "quotaGroup")?;
    for (value, key) in [
        (model.context, "context"),
        (model.input, "input"),
        (model.output, "output"),
        (model.reasoning_budget, "reasoningBudget"),
    ] {
        int(value, 1, u64::MAX, path, key)?;
    }
    if let Some(models) = &model.failover_models {
        strings(models, 16, 1, ANY, path, "failoverModels")?;
    }
    if let Some(StructuredOutput::Format(format)) = &model.structured_output {
        len(&format.name, 1, 64, path, "structuredOutput.name")?;
    }
    cost(&model.cost, path)?;
    for (id, variant) in model.variants.iter().flatten() {
        let at = join(&join(path, "variants"), id);
        opt_len(&variant.name, 1, ANY, &at, "name")?;
        if let Some(temperature) = variant.temperature {
            range(temperature, 0.0, 2.0, &at, "temperature")?;
        }
        int(
            variant.max_output_tokens,
            1,
            u64::MAX,
            &at,
            "maxOutputTokens",
        )?;
        cost(&variant.cost, &at)?;
    }
    Ok(())
}

/// The first problem of one model's metadata, limits against the context window included.
pub fn validate_model(entry: &mut ModelConfig) -> Result<(), Issue> {
    model(entry, "")?;
    limits(entry, "")
}
