//! The body of a Gemini request.

use fl_base::Result;
use fl_events::provider::{ModelRequest, ToolChoice};
use fl_provider_wire::ProviderRuntime;
use serde_json::{Value, json};

use super::contents::gemini_contents;
use crate::compat::{add_extra_fields, api_model, dynamic_system, response_format};
use crate::fields::{JsonObject, object};
use crate::forced_tools::resolve_tool_choice;
use crate::model_family::gemini_major;
use crate::schema::gemini_schema;
use crate::thinking::gemini_thinking;
use crate::tool_order::ordered;

// ponytail: Gemini caches equal prefixes by itself; explicit cached contents have a life to manage
// and come only when that is not enough.
/// Fails when an attachment cannot go to this API.
pub(super) fn build_gemini_body(
    request: &ModelRequest,
    runtime: &ProviderRuntime,
) -> Result<JsonObject> {
    let model = runtime.model_config(&request.model);
    let thinking = gemini_thinking(request, runtime);
    let choice = resolve_tool_choice(request, runtime, &thinking);

    let mut body = JsonObject::new();
    let mut put = |key: &str, value: Value| body.insert(key.to_owned(), value);
    let wants_signatures = gemini_major(api_model(request)).is_some_and(|major| major >= 3);
    let contents = gemini_contents(&request.messages, wants_signatures)?;
    put("contents", contents.into());
    let stable = Some(request.system.as_str()).filter(|text| !text.is_empty());
    let system: Vec<Value> = stable
        .into_iter()
        .chain(dynamic_system(request))
        .map(|text| json!({ "text": text }))
        .collect();
    if !system.is_empty() {
        put("systemInstruction", json!({ "parts": system }));
    }
    let (tools, _) = ordered(&request.tools);
    if !tools.is_empty() {
        let declarations: Vec<Value> = tools
            .iter()
            .map(|tool| {
                json!({
                    "name": tool.schema.name,
                    "description": tool.schema.description,
                    "parameters": gemini_schema(&tool.schema.parameters),
                })
            })
            .collect();
        put("tools", json!([{ "functionDeclarations": declarations }]));
    }
    let mut generation = object(json!({ "maxOutputTokens": choice.max_tokens }));
    let takes_temperature = model.is_none_or(|model| model.temperature != Some(false));
    if let Some(temperature) = request.temperature.filter(|_| takes_temperature) {
        generation.insert("temperature".into(), temperature.into());
    }
    generation.extend(thinking);
    if let Some(format) = response_format(request, model) {
        generation.insert("responseMimeType".into(), "application/json".into());
        let schema = gemini_schema(&format.schema);
        generation.insert("responseSchema".into(), schema.into());
    }
    put("generationConfig", generation.into());
    if let Some(choice) = choice.tool_choice {
        let mode = match choice {
            ToolChoice::Auto => "AUTO",
            ToolChoice::Required => "ANY",
            ToolChoice::None => "NONE",
        };
        put(
            "toolConfig",
            json!({ "functionCallingConfig": { "mode": mode } }),
        );
    }
    add_extra_fields(&mut body, runtime, model, request);
    Ok(body)
}
