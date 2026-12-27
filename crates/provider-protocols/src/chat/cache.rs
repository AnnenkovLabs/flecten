//! Prompt cache breakpoints for Claude behind OpenRouter.

use fl_events::message::Message;
use serde_json::{Value, json};

use crate::fields::{has_type, text};

/// How many messages end a cached prefix.
const MESSAGE_BREAKPOINTS: usize = 2;

fn mark(message: &mut Value, control: &Value) -> bool {
    match message.get_mut("content") {
        Some(Value::String(content)) if !content.is_empty() => {
            let block = json!({ "type": "text", "text": content, "cache_control": control });
            message["content"] = json!([block]);
            true
        }
        Some(Value::Array(blocks)) => {
            let mut blocks = blocks.iter_mut().rev().filter_map(Value::as_object_mut);
            let markable =
                blocks.find(|block| !(has_type(block, "text") && text(block, "text") == Some("")));
            let Some(block) = markable else {
                return false;
            };
            block.insert("cache_control".into(), control.clone());
            true
        }
        _ => false,
    }
}

fn is_ephemeral(message: &Message) -> bool {
    message.as_user().is_some_and(|user| user.ephemeral)
}

/// Marks the last lasting message and the user message or group of results before it. `converted`
/// holds the same messages as the endpoint reads them.
pub(super) fn mark_messages(converted: &mut [Value], messages: &[&Message], control: &Value) {
    let mut left = MESSAGE_BREAKPOINTS;
    let mut in_marked_group = false;
    let lasting = messages
        .iter()
        .zip(converted)
        .rev()
        .filter(|(message, _)| !is_ephemeral(message));
    for (at, (message, target)) in lasting.enumerate() {
        if left == 0 {
            break;
        }
        let is_result = matches!(message, Message::Tool(_));
        if in_marked_group && is_result {
            continue;
        }
        in_marked_group = false;
        if at > 0 && matches!(message, Message::Assistant(_)) {
            continue;
        }
        if mark(target, control) {
            left -= 1;
            in_marked_group = is_result;
        }
    }
}
