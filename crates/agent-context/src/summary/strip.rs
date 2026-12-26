//! Hides the call that asked for a compaction, so the model writes the summary on the prompt it had
//! before.

use fl_events::Message;
use serde_json::Value;

/// Removes one call with its result from the history.
pub(crate) fn strip_tool_call(messages: &mut Vec<Message>, call_id: &str) {
    let answers = |message: &Message| {
        message
            .as_tool()
            .is_some_and(|result| result.tool_call_id == call_id)
    };
    if let Some(at) = messages.iter().rposition(answers) {
        messages.remove(at);
    }
    let found = messages.iter().enumerate().rev().find_map(|(at, message)| {
        let calls = &message.as_assistant()?.tool_calls;
        Some((at, calls.iter().position(|call| call.id == call_id)?))
    });
    let Some((at, index)) = found else {
        return;
    };
    let Message::Assistant(turn) = &mut messages[at] else {
        return;
    };
    turn.tool_calls.retain(|call| call.id != call_id);
    if turn.tool_calls.is_empty() {
        messages.remove(at);
        return;
    }
    turn.provider_data = turn
        .provider_data
        .take()
        .and_then(|data| strip_provider_data(data, call_id, index));
}

/// Data of a provider mirrors the calls of the turn. Where the call cannot be found the data goes,
/// because a provider refuses a call without a result.
fn strip_provider_data(mut data: Value, call_id: &str, index: usize) -> Option<Value> {
    let Some(kind) = data.as_object().map(|fields| fields.get("kind")) else {
        return Some(data);
    };
    let (list, is_call): (_, fn(&Value, &str) -> bool) = match kind.and_then(Value::as_str) {
        Some("openrouter") => return Some(data),
        Some("anthropic") => ("blocks", |entry, id| {
            entry["type"] == "tool_use" && entry["id"] == id
        }),
        Some("openai-responses") => ("items", |entry, id| {
            entry["type"] == "function_call" && (entry["call_id"] == id || entry["id"] == id)
        }),
        Some("gemini") => {
            let parts = data.get_mut("parts")?.as_array_mut()?;
            return strip_gemini(parts, call_id, index).then_some(data);
        }
        _ => return None,
    };
    let entries = data.get_mut(list)?.as_array_mut()?;
    let before = entries.len();
    entries.retain(|entry| !is_call(entry, call_id));
    (entries.len() < before && !entries.is_empty()).then_some(data)
}

/// Older Gemini parts have no ids; there the place among the calls decides.
fn strip_gemini(parts: &mut Vec<Value>, call_id: &str, index: usize) -> bool {
    let before = parts.len();
    let mut place = 0;
    parts.retain(|part| {
        let Some(call) = part.get("functionCall").filter(|call| call.is_object()) else {
            return true;
        };
        let here = place == index;
        place += 1;
        match call.get("id") {
            Some(id) => id != call_id,
            None => !here,
        }
    });
    parts.len() < before && !parts.is_empty()
}

#[cfg(test)]
mod tests {
    use fl_events::{AssistantMessage, ToolMessage};
    use serde_json::json;

    use super::*;

    fn turn(ids: &[&str], data: Option<Value>) -> Message {
        let call = |id: &&str| json!({"id": id, "name": "read", "args": {}});
        let calls: Vec<Value> = ids.iter().map(call).collect();
        AssistantMessage {
            tool_calls: serde_json::from_value(Value::Array(calls)).unwrap(),
            provider_data: data,
            ..AssistantMessage::default()
        }
        .into()
    }

    fn result(id: &str) -> Message {
        ToolMessage {
            tool_call_id: id.to_owned(),
            ..ToolMessage::default()
        }
        .into()
    }

    #[test]
    fn a_lone_call_takes_its_turn_along() {
        let mut messages = vec![
            turn(&["a"], None),
            result("a"),
            turn(&["b"], None),
            result("b"),
        ];
        strip_tool_call(&mut messages, "b");
        assert_eq!(messages, [turn(&["a"], None), result("a")]);
        strip_tool_call(&mut messages, "missing");
        assert_eq!(messages.len(), 2);
    }

    #[test]
    fn provider_data_loses_the_same_call() {
        let gemini = |id: Option<&str>| match id {
            Some(id) => json!({"functionCall": {"name": "read", "id": id}}),
            None => json!({"functionCall": {"name": "read"}}),
        };
        let cases = [
            (
                json!({"kind": "anthropic", "blocks": [
                    {"type": "text", "text": "t"},
                    {"type": "tool_use", "id": "a"},
                    {"type": "tool_use", "id": "b"}]}),
                Some(json!({"kind": "anthropic", "blocks": [
                    {"type": "text", "text": "t"},
                    {"type": "tool_use", "id": "a"}]})),
            ),
            (
                json!({"kind": "openai-responses", "items": [
                    {"type": "function_call", "id": "fc", "call_id": "b"},
                    {"type": "function_call", "id": "a"}]}),
                Some(json!({"kind": "openai-responses", "items": [
                    {"type": "function_call", "id": "a"}]})),
            ),
            (
                json!({"kind": "gemini", "parts": [gemini(None), {"text": "t"}, gemini(None)]}),
                Some(json!({"kind": "gemini", "parts": [gemini(None), {"text": "t"}]})),
            ),
            (
                json!({"kind": "gemini", "parts": [gemini(Some("b")), gemini(Some("a"))]}),
                Some(json!({"kind": "gemini", "parts": [gemini(Some("a"))]})),
            ),
            (
                json!({"kind": "openrouter", "x": 1}),
                Some(json!({"kind": "openrouter", "x": 1})),
            ),
            (
                json!({"kind": "anthropic", "blocks": [{"type": "text"}]}),
                None,
            ),
            (json!({"kind": "unknown"}), None),
        ];
        for (before, after) in cases {
            let mut messages = vec![turn(&["a", "b"], Some(before)), result("a"), result("b")];
            strip_tool_call(&mut messages, "b");
            assert_eq!(messages, [turn(&["a"], after), result("a")]);
        }
    }
}
