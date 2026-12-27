//! models.dev entries as provider and model settings.

use fl_config::{
    CostTier, Modalities, ModelConfig, ModelCost, ModelVariant, Protocol, ProtocolBaseUrls,
    ReasoningMode, StructuredOutput, validate_model,
};
use fl_proto::model_name::format_model_name;
use fl_proto::reasoning_effort::ReasoningEffort;
use indexmap::{IndexMap, IndexSet};

use crate::models_dev::{Amount, CatalogProvider, RawCost, RawModel, RawProvider};
use crate::names::is_chat_model;
use crate::routing::{base_url_for, protocol_for, same_origin, set_url, supported_sdk, url_of};
use crate::wanted::Wanted;

fn cost_from(raw: &RawCost) -> ModelCost {
    let value = |amount: Option<Amount>| amount.map(|amount| amount.0);
    let tiers = raw.tiers.iter().flatten().filter_map(|tier| {
        let at = tier.tier.as_ref()?;
        (at.kind.as_deref() == Some("context")).then(|| CostTier {
            above: at.size.unwrap_or_default(),
            input: value(tier.cost.input).unwrap_or(0.0),
            output: value(tier.cost.output).unwrap_or(0.0),
            cache_read: value(tier.cost.cache_read),
            cache_write: value(tier.cost.cache_write),
        })
    });
    ModelCost {
        input: value(raw.input).unwrap_or(0.0),
        output: value(raw.output).unwrap_or(0.0),
        cache_read: value(raw.cache_read),
        cache_write: value(raw.cache_write),
        tiers: tiers.filter(|tier| tier.above > 0).collect(),
    }
}

fn variants_from(raw: &RawModel) -> Option<IndexMap<String, ModelVariant>> {
    let modes = raw.experimental.as_ref()?.modes.as_ref()?;
    let variants: IndexMap<_, _> = modes
        .iter()
        .map(|(name, mode)| {
            let request = mode.provider.as_ref();
            let variant = ModelVariant {
                name: Some(format_model_name(name)),
                cost: mode.cost.as_ref().map(cost_from),
                body: request.and_then(|request| request.body.clone()),
                headers: request.and_then(|request| request.headers.clone()),
                ..Default::default()
            };
            (name.clone(), variant)
        })
        .collect();
    (!variants.is_empty()).then_some(variants)
}

/// None for a model whose metadata breaks the rules of the settings.
fn model_from_raw(id: &str, raw: &RawModel, protocol: Option<Protocol>) -> Option<ModelConfig> {
    let limit = |pick: fn(&crate::models_dev::RawLimit) -> Option<Amount>| match raw
        .limit
        .as_ref()
        .and_then(pick)
    {
        Some(Amount(value)) if value != 0.0 => (value.fract() == 0.0).then_some(Some(value as u64)),
        _ => Some(None),
    };
    let options = raw.reasoning_options.as_deref().unwrap_or_default();
    let of_kind = |kind: &str| options.iter().find(|o| o.kind.as_deref() == Some(kind));
    let levels: Vec<ReasoningEffort> = of_kind("effort")
        .and_then(|option| option.values.as_ref())
        .into_iter()
        .flatten()
        .filter_map(|value| ReasoningEffort::from_name(value))
        .collect();
    let toggle = of_kind("toggle").is_some();
    let mode = if !levels.is_empty() {
        Some(ReasoningMode::Effort)
    } else if of_kind("budget_tokens").is_some() {
        Some(ReasoningMode::Budget)
    } else {
        toggle.then_some(ReasoningMode::Toggle)
    };
    let present = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
    let modalities = raw.modalities.as_ref();
    let sees = modalities
        .and_then(|m| m.input.as_ref())
        .is_some_and(|input| input.iter().any(|kind| kind == "image"));
    let mut model = ModelConfig {
        name: Some(
            present(&raw.name)
                .filter(|name| name != id)
                .unwrap_or_else(|| format_model_name(id)),
        ),
        protocol,
        context: limit(|l| l.context)?,
        input: limit(|l| l.input)?,
        output: limit(|l| l.output)?,
        tools: raw.tool_call,
        reasoning: raw.reasoning,
        reasoning_mode: mode,
        reasoning_levels: (!levels.is_empty()).then_some(levels),
        reasoning_toggle: toggle.then_some(true),
        audio: modalities
            .and_then(|m| m.input.as_ref())
            .is_some_and(|inputs| inputs.iter().any(|m| m == "audio"))
            .then_some(true),
        video: modalities
            .and_then(|m| m.input.as_ref())
            .is_some_and(|inputs| inputs.iter().any(|m| m == "video"))
            .then_some(true),
        vision: (sees || raw.attachment == Some(true)).then_some(true),
        temperature: raw.temperature,
        structured_output: raw.structured_output.map(StructuredOutput::Supported),
        cost: raw.cost.as_ref().map(cost_from),
        knowledge: present(&raw.knowledge),
        release_date: present(&raw.release_date),
        open_weights: raw.open_weights,
        attachment: raw.attachment,
        canonical_id: present(&raw.canonical_model_id),
        modalities: modalities.map(|m| Modalities {
            input: m.input.clone(),
            output: m.output.clone(),
        }),
        variants: variants_from(raw),
        source: Some("models.dev".to_owned()),
        ..Default::default()
    };
    validate_model(&mut model).ok()?;
    Some(model)
}

pub(crate) fn provider_from_raw(
    id: &str,
    raw: RawProvider,
    wanted: Option<&Wanted>,
) -> fl_base::Result<Option<CatalogProvider>> {
    let api = raw.api.as_deref();
    let npm = raw.npm.as_deref();
    let Some(base_url) = base_url_for(id, api).filter(|_| supported_sdk(npm)) else {
        return Ok(None);
    };
    let protocol = protocol_for(id, npm, api);
    let mut urls = ProtocolBaseUrls::default();
    let mut models = IndexMap::new();
    let mut seen = IndexSet::new();
    for (model_id, model) in raw.models.unwrap_or_default() {
        let outputs = model.modalities.as_ref().and_then(|m| m.output.as_deref());
        if !is_chat_model(&model_id, outputs.unwrap_or_default()) {
            continue;
        }
        let api_id = model.id.clone().unwrap_or_else(|| model_id.clone());
        // A repeated id costs that entry, not the whole catalog.
        if !seen.insert(api_id.trim().to_lowercase()) {
            continue;
        }
        let own = model.provider.as_ref().and_then(|endpoint| {
            let npm = endpoint.npm.as_deref().filter(|npm| !npm.is_empty())?;
            supported_sdk(Some(npm)).then(|| protocol_for("", Some(npm), endpoint.api.as_deref()))
        });
        let override_protocol = own.filter(|own| *own != protocol);
        if let Some(other) = override_protocol {
            let own_api = model.provider.as_ref().and_then(|e| e.api.as_deref());
            if let Some(url) = base_url_for("", own_api)
                && same_origin(&base_url, &url)
                && url_of(&urls, other).is_none()
            {
                set_url(&mut urls, other, url);
            }
        }
        let canonical = model.canonical_model_id.as_deref();
        if wanted.is_some_and(|wanted| !wanted.covers(&model_id, canonical)) {
            continue;
        }
        if let Some(mapped) = model_from_raw(&api_id, &model, override_protocol) {
            models.insert(model_id, mapped);
        }
    }
    if models.is_empty() {
        return Ok(None);
    }
    let protocol_base_urls = (urls != ProtocolBaseUrls::default()).then(|| {
        set_url(&mut urls, protocol, base_url.clone());
        urls
    });
    Ok(Some(CatalogProvider {
        id: id.to_owned(),
        name: raw
            .name
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| format_model_name(id)),
        protocol,
        base_url,
        protocol_base_urls,
        api_key_env: raw
            .env
            .and_then(|env| env.into_iter().next())
            .filter(|name| !name.is_empty()),
        models,
        source: "models.dev".to_owned(),
    }))
}
