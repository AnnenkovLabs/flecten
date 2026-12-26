//! Which events show that the model still works on its answer.

use fl_base::strings::trim;
use serde_json::Value;

use super::SseMessage;

const TEXT_FIELDS: [&str; 4] = [
    "content",
    "reasoning_content",
    "reasoning",
    "reasoning_text",
];

/// False for pings and for pieces of a chat answer with nothing in them.
pub(super) fn moves_on(message: &SseMessage) -> bool {
    let data = trim(&message.data);
    if message.event == "ping" || data.is_empty() {
        return false;
    }
    let Ok(Value::Object(frame)) = serde_json::from_str(data) else {
        return true;
    };
    if frame.get("type").and_then(Value::as_str) == Some("ping") {
        return false;
    }
    let Some(choices) = frame.get("choices").and_then(Value::as_array) else {
        return true;
    };
    frame.contains_key("usage")
        || frame.contains_key("error")
        || !choices.iter().all(is_empty_choice)
}

fn is_filled(value: Option<&Value>) -> bool {
    match value {
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(items)) => !items.is_empty(),
        _ => false,
    }
}

fn is_empty_choice(choice: &Value) -> bool {
    let Some(choice) = choice.as_object() else {
        return false;
    };
    if choice
        .get("finish_reason")
        .is_some_and(|reason| !reason.is_null())
        || choice.contains_key("message")
    {
        return false;
    }
    let Some(delta) = choice.get("delta").and_then(Value::as_object) else {
        return true;
    };
    let is_list =
        |key: &str| delta.get(key).is_some_and(Value::is_array) && is_filled(delta.get(key));
    let has_text = TEXT_FIELDS.iter().any(|field| is_filled(delta.get(*field)));
    let is_refusal = delta
        .get("refusal")
        .and_then(Value::as_str)
        .is_some_and(|text| !text.is_empty());
    !(is_list("tool_calls") || is_list("reasoning_details") || has_text || is_refusal)
}
