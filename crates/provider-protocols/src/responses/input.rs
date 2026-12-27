//! The history as input items of the Responses API.

use fl_base::Result;
use fl_events::message::{AssistantMessage, Message};
use serde_json::{Value, json};

use crate::compat::call_arguments;
use crate::fields::{has_type, list, text};
use crate::input_media::{responses_media, user_parts};

/// Whether an item is something the model wrote after its reasoning.
fn is_output(item: &Value) -> bool {
    let Some(item) = item.as_object() else {
        return false;
    };
    let is_other = [
        "video_metadata_call_output",
        "video_read_call_output",
        "reasoning",
        "function_call_output",
        "configuration_update",
    ]
    .iter()
    .any(|kind| has_type(item, kind));
    !is_other && text(item, "role") != Some("user")
}

pub(super) fn is_reasoning(item: &Value) -> bool {
    item.as_object()
        .is_some_and(|item| has_type(item, "reasoning"))
}

/// Leaves out reasoning without an output right after it, which the API refuses.
pub(super) fn without_orphan_reasoning(items: Vec<Value>) -> Vec<Value> {
    let mut kept: Vec<Value> = Vec::with_capacity(items.len());
    for item in items.into_iter().filter(Value::is_object) {
        if !is_output(&item) && kept.last().is_some_and(is_reasoning) {
            kept.pop();
        }
        kept.push(item);
    }
    if kept.last().is_some_and(is_reasoning) {
        kept.pop();
    }
    kept
}

/// The items of an answer as the API sent them. Encrypted reasoning and item ids mean something
/// only to the account that produced them.
fn native_items(
    message: &AssistantMessage,
    account: Option<&str>,
    video: bool,
    provider: &str,
) -> Option<Vec<Value>> {
    let data = message.provider_data.as_ref()?.as_object()?;
    if text(data, "kind") != Some("openai-responses") {
        return None;
    }
    let items = list(data, "items")?.clone();
    if items.iter().any(super::video::is_call)
        && (!video || !super::video::same_connection(data, account, provider))
    {
        return None;
    }
    if text(data, "account") == account {
        return Some(items);
    }
    let own = items
        .into_iter()
        .filter(|item| item.is_object() && !is_reasoning(item));
    let nameless = own.map(|mut item| {
        if let Some(item) = item.as_object_mut() {
            item.shift_remove("id");
        }
        item
    });
    Some(nameless.collect())
}

fn assistant_items(message: &AssistantMessage) -> Vec<Value> {
    let text = Some(&message.content).filter(|content| !content.is_empty());
    let text = text.map(|content| {
        json!({
            "type": "message",
            "role": "assistant",
            "content": [{ "type": "output_text", "text": content }],
        })
    });
    let calls = message.tool_calls.iter().map(|call| {
        json!({
            "type": "function_call",
            "call_id": call.id,
            "name": call.name,
            "arguments": call_arguments(&call.args),
        })
    });
    text.into_iter().chain(calls).collect()
}

/// The items of one message.
pub(super) fn input_items(
    message: &Message,
    account: Option<&str>,
    video: bool,
    history: &[Message],
    provider: &str,
) -> Result<Vec<Value>> {
    if video && let Some(items) = super::video::reply(message, history, account, provider) {
        return Ok(items);
    }
    Ok(match message {
        Message::User(user) => {
            let part = |content: String| json!({ "type": "input_text", "text": content });
            let mut content = Vec::new();
            if video {
                content.extend(user.recordings.iter().flatten().map(|video| {
                    json!({
                        "type":"input_video_reference",
                        "execution":"client",
                        "video_id":super::video::video_id(&video.path)
                    })
                }));
            }
            content.extend(user_parts(user, part, responses_media)?);
            vec![json!({ "role": "user", "content": content })]
        }
        Message::Assistant(answer) => native_items(answer, account, video, provider)
            .map(without_orphan_reasoning)
            .filter(|items| !items.is_empty())
            .unwrap_or_else(|| assistant_items(answer)),
        Message::Tool(tool) => vec![json!({
            "type": "function_call_output",
            "call_id": tool.tool_call_id,
            "output": tool.content,
        })],
    })
}
