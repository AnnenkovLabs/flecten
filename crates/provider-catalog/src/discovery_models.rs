//! Model lists returned by provider APIs (OpenAI, Anthropic, Gemini), read into model settings.

use fl_base::json::JsonObject;
use fl_base::strings::is_digits;
use fl_config::{Modalities, ModelConfig, Protocol, ReasoningMode};
use fl_proto::model_name::format_model_name;
use fl_proto::reasoning_effort::ReasoningEffort;
use serde_json::Value;

use crate::discovery_cost::cost_from_api;
use crate::names::is_chat_model;

/// A listed model: its id, the protocol-specific settings and the raw entry.
pub(crate) struct Listed {
    pub id: String,
    pub model: ModelConfig,
    pub raw: JsonObject,
}

fn objects(value: Value) -> Option<Vec<JsonObject>> {
    let Value::Array(items) = value else {
        return None;
    };
    items
        .into_iter()
        .map(|item| match item {
            Value::Object(map) => Some(map),
            _ => None,
        })
        .collect()
}

/// The entries of a model list, or None when the answer is not one.
pub(crate) fn list_items(body: Value, protocol: Protocol) -> Option<Vec<JsonObject>> {
    let mut body = match body {
        Value::Object(body) => body,
        array if matches!(protocol, Protocol::OpenaiChat | Protocol::OpenaiResponses) => {
            return objects(array);
        }
        _ => return None,
    };
    let mut field = |key: &str| match body.remove(key) {
        None => Some(None),
        Some(value) => objects(value).map(Some),
    };
    match protocol {
        Protocol::AnthropicMessages => field("data")?,
        Protocol::Gemini => field("models")?,
        _ => {
            let (data, models) = (field("data")?, field("models")?);
            Some(data.or(models).unwrap_or_default())
        }
    }
}

/// The settings of one entry; None for entries that are no chat model.
pub(crate) fn listed(raw: JsonObject, protocol: Protocol) -> Option<Listed> {
    let model = match protocol {
        Protocol::Gemini => gemini_model(&raw)?,
        Protocol::AnthropicMessages => {
            raw.get("id")?.as_str()?;
            openai_model(&raw)?
        }
        _ => openai_model(&raw)?,
    };
    let stripped = || {
        let name = raw.get("name")?.as_str()?;
        Some(name.strip_prefix("models/").unwrap_or(name).to_owned())
    };
    let id = match raw.get("id").and_then(Value::as_str) {
        Some(id) => id.to_owned(),
        None => stripped()?,
    };
    (!id.is_empty()).then_some(Listed { id, model, raw })
}

fn number<'a>(values: impl IntoIterator<Item = Option<&'a Value>>) -> Option<u64> {
    values.into_iter().flatten().find_map(|value| match value {
        Value::Number(_) => value
            .as_f64()
            .filter(|v| *v > 0.0 && v.fract() == 0.0)
            .map(|v| v as u64),
        Value::String(text) if is_digits(text) => text.parse().ok(),
        _ => None,
    })
}

fn boolean<'a>(values: impl IntoIterator<Item = Option<&'a Value>>) -> Option<bool> {
    values.into_iter().flatten().find_map(|value| match value {
        Value::Bool(flag) => Some(*flag),
        Value::String(text) if text == "true" => Some(true),
        Value::String(text) if text == "false" => Some(false),
        _ => None,
    })
}

fn strings(value: Option<&Value>) -> Vec<String> {
    let items = value.and_then(Value::as_array).into_iter().flatten();
    items
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect()
}

fn openai_model(raw: &JsonObject) -> Option<ModelConfig> {
    let text = |key: &str| raw.get(key).and_then(Value::as_str);
    let id = text("id")
        .or_else(|| text("name"))
        .filter(|id| !id.is_empty())?;
    let part = |key: &str| raw.get(key).and_then(Value::as_object);
    let capabilities = part("capabilities");
    let limit = part("limit");
    let top = part("top_provider");
    let architecture = part("architecture");
    let modalities = part("modalities");
    let features = part("features");
    let of = |map: Option<&'_ JsonObject>, key: &str| map.and_then(|map| map.get(key)).cloned();
    let list = |map, key| strings(of(map, key).as_ref());
    let mut inputs = list(architecture, "input_modalities");
    inputs.extend(list(Some(raw), "input_modalities"));
    inputs.extend(list(modalities, "input"));
    let mut outputs = list(architecture, "output_modalities");
    outputs.extend(list(modalities, "output"));
    if !is_chat_model(id, &outputs) {
        return None;
    }
    let cap = |key: &str| capabilities.and_then(|map| map.get(key));
    let feature = |key: &str| features.and_then(|map| map.get(key));
    let top = |key: &str| top.and_then(|map| map.get(key));
    let limit = |key: &str| limit.and_then(|map| map.get(key));
    let explicit = boolean([
        cap("reasoning"),
        cap("thinking"),
        raw.get("reasoning"),
        raw.get("supports_reasoning"),
        raw.get("supports_thinking"),
        raw.get("supportsThinking"),
        feature("reasoning"),
        feature("thinking"),
    ]);
    let vision = if inputs
        .iter()
        .any(|kind| kind == "image" || kind == "vision")
    {
        Some(true)
    } else {
        boolean([
            raw.get("vision"),
            raw.get("supports_vision"),
            raw.get("supportsVision"),
            raw.get("supports_images"),
            raw.get("supportsImages"),
            cap("vision"),
            cap("image_input"),
            feature("vision"),
        ])
    };
    let name = text("display_name")
        .filter(|name| !name.is_empty())
        .or_else(|| text("name").filter(|name| *name != id && !name.is_empty()))
        .map_or_else(|| format_model_name(id), str::to_owned);

    let options = raw.get("reasoning_options").and_then(Value::as_array);
    let of_kind = |kind: &str| {
        let mut entries = options.into_iter().flatten().filter_map(Value::as_object);
        entries.find(|entry| entry.get("type").and_then(Value::as_str) == Some(kind))
    };
    let levels: Vec<ReasoningEffort> = strings(of_kind("effort").and_then(|e| e.get("values")))
        .iter()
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
    let owned = |key: &str| text(key).map(str::to_owned);
    let some = |list: Vec<String>| (!list.is_empty()).then_some(list);
    Some(ModelConfig {
        name: Some(name),
        context: number([
            raw.get("context_length"),
            raw.get("max_context_length"),
            raw.get("context_window"),
            limit("context"),
            top("context_length"),
        ]),
        input: number([
            raw.get("max_input_tokens"),
            limit("input"),
            top("max_input_tokens"),
        ]),
        output: number([
            raw.get("max_output_tokens"),
            raw.get("max_completion_tokens"),
            limit("output"),
            top("max_completion_tokens"),
        ]),
        tools: boolean([
            cap("function_calling"),
            cap("tools"),
            cap("tool_use"),
            raw.get("tool_call"),
            raw.get("supports_tools"),
            raw.get("supports_tool_use"),
            raw.get("supportsTools"),
            raw.get("supports_function_calling"),
            feature("tool_call"),
        ]),
        reasoning: explicit.or_else(|| id.to_lowercase().ends_with("-thinking").then_some(true)),
        audio: inputs.iter().any(|m| m == "audio").then_some(true),
        video: inputs.iter().any(|m| m == "video").then_some(true),
        vision,
        prompt_cache: boolean([
            raw.get("supportsPromptCache"),
            raw.get("supports_prompt_cache"),
            cap("prompt_cache"),
        ]),
        structured_output: boolean([
            cap("structured_output"),
            raw.get("structured_output"),
            feature("structured_output"),
        ])
        .map(fl_config::StructuredOutput::Supported),
        reasoning_mode: mode,
        reasoning_levels: (!levels.is_empty()).then_some(levels),
        reasoning_toggle: toggle.then_some(true),
        cost: cost_from_api(raw),
        knowledge: owned("knowledge"),
        release_date: owned("release_date"),
        open_weights: boolean([raw.get("open_weights")]),
        attachment: boolean([raw.get("attachment")]),
        canonical_id: owned("canonical_model_id"),
        modalities: (!inputs.is_empty() || !outputs.is_empty()).then(|| Modalities {
            input: some(inputs),
            output: some(outputs),
        }),
        source: Some("api".to_owned()),
        ..Default::default()
    })
}

// ponytail: the Gemini list has no thinking flag; these families are known to think.
fn thinks_by_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    ["thinking", "gemini-2.5", "gemini-3"]
        .iter()
        .any(|marker| lower.contains(marker))
}

fn gemini_model(raw: &JsonObject) -> Option<ModelConfig> {
    let name = raw.get("name")?.as_str()?;
    let name = name.strip_prefix("models/").unwrap_or(name);
    let methods = strings(raw.get("supportedGenerationMethods"));
    let generates = methods.iter().any(|method| method == "generateContent");
    if name.is_empty() || (!methods.is_empty() && !generates) || !is_chat_model(name, &[]) {
        return None;
    }
    let display = raw.get("displayName").and_then(Value::as_str);
    Some(ModelConfig {
        name: Some(
            display
                .filter(|display| !display.is_empty())
                .map_or_else(|| format_model_name(name), str::to_owned),
        ),
        context: number([raw.get("inputTokenLimit")]),
        output: number([raw.get("outputTokenLimit")]),
        tools: generates.then_some(true),
        reasoning: thinks_by_name(name).then_some(true),
        source: Some("api".to_owned()),
        ..Default::default()
    })
}
