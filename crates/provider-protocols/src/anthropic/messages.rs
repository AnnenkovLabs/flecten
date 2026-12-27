//! The history as the Messages API reads it.

use std::collections::{HashMap, HashSet};

use fl_base::Result;
use fl_base::strings::trim;
use fl_config::PromptCacheTtl;
use fl_events::message::{AssistantMessage, Message, ToolMessage};
use fl_proto::reasoning_effort::ReasoningEffort;
use serde_json::{Value, json};

use super::refused::is_refused;
use crate::compat::{cache_control, from_elsewhere};
use crate::fields::{filled, has_type, list, text};
use crate::input_media::{anthropic_media, user_parts};

/// How many messages end a cached prefix.
const MESSAGE_BREAKPOINTS: usize = 2;

struct Turn {
    role: &'static str,
    blocks: Vec<Value>,
    /// The new level of a message that only changes it.
    effort: Option<ReasoningEffort>,
    /// It changes with every request, so nothing after it can be cached.
    ephemeral: bool,
}

impl Turn {
    fn new(role: &'static str, blocks: Vec<Value>) -> Self {
        Self {
            role,
            blocks,
            effort: None,
            ephemeral: false,
        }
    }
}

/// An id another model gave can hold characters that this API refuses.
fn call_id(id: &str) -> String {
    let allowed = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    id.replace(|c| !allowed(c), "_")
}

/// The blocks of the answer as the API sent them. Thinking without a signature, or that the API
/// refused, cannot go back.
fn native_blocks(message: &AssistantMessage, server: &str) -> Option<Vec<Value>> {
    if from_elsewhere(message, server) {
        return None;
    }
    let data = message.provider_data.as_ref()?.as_object()?;
    if text(data, "kind") != Some("anthropic") {
        return None;
    }
    let is_unsigned = |block: &Value| {
        block.as_object().is_some_and(|block| {
            has_type(block, "thinking") && filled(block, "signature").is_none()
        })
    };
    let kept: Vec<Value> = list(data, "blocks")?
        .iter()
        .filter(|block| !is_unsigned(block) && !is_refused(block))
        .cloned()
        .collect();
    (!kept.is_empty()).then_some(kept)
}

fn assistant_blocks(message: &AssistantMessage) -> Vec<Value> {
    let text = Some(&message.content).filter(|content| !trim(content).is_empty());
    let text = text.map(|content| json!({ "type": "text", "text": content }));
    let calls = message.tool_calls.iter().map(|call| {
        let input = match &call.args {
            Value::Object(_) => call.args.clone(),
            _ => json!({}),
        };
        let id = call_id(&call.id);
        json!({ "type": "tool_use", "id": id, "name": call.name, "input": input })
    });
    text.into_iter().chain(calls).collect()
}

/// The result of a call, and the text that has to follow all the results.
fn tool_result(message: &ToolMessage, references: &HashSet<&str>) -> (Value, Option<Value>) {
    let loaded: Vec<Value> = message
        .loaded_tools
        .iter()
        .flatten()
        .filter(|name| references.contains(name.as_str()))
        .map(|name| json!({ "type": "tool_reference", "tool_name": name }))
        .collect();
    let id = call_id(&message.tool_call_id);
    if !loaded.is_empty() {
        // Text cannot stand beside references, and an error result may hold text only; the note
        // says what went wrong.
        let note = message.load_note.as_ref().filter(|note| !note.is_empty());
        return (
            json!({ "type": "tool_result", "tool_use_id": id, "content": loaded }),
            note.map(|note| json!({ "type": "text", "text": note })),
        );
    }
    let mut result =
        json!({ "type": "tool_result", "tool_use_id": id, "content": message.content });
    if message.is_error == Some(true) {
        result["is_error"] = true.into();
    }
    (result, None)
}

fn push_user(turns: &mut Vec<Turn>, mut blocks: Vec<Value>, ephemeral: bool) {
    match turns.last_mut() {
        Some(last) if last.role == "user" && !last.ephemeral && !ephemeral => {
            last.blocks.append(&mut blocks);
        }
        _ => turns.push(Turn {
            ephemeral,
            ..Turn::new("user", blocks)
        }),
    }
}

/// Ends a cached prefix at the last block that can carry one.
fn mark_cache(blocks: &mut [Value], ttl: PromptCacheTtl) -> bool {
    let markable = blocks
        .iter_mut()
        .rev()
        .filter_map(Value::as_object_mut)
        .find(|block| {
            let is_thinking = has_type(block, "thinking") || has_type(block, "redacted_thinking");
            let is_empty = has_type(block, "text") && text(block, "text") == Some("");
            !is_thinking && !is_empty
        });
    let Some(block) = markable else {
        return false;
    };
    block.insert("cache_control".into(), cache_control(ttl));
    true
}

/// Marks the last lasting message and the user message before it.
fn mark_messages(turns: &mut [Turn], ttl: PromptCacheTtl) {
    let mut left = MESSAGE_BREAKPOINTS;
    let lasting = turns.iter_mut().rev().filter(|turn| !turn.ephemeral);
    for (at, turn) in lasting.enumerate() {
        if left == 0 {
            break;
        }
        if (at == 0 || turn.role == "user") && mark_cache(&mut turn.blocks, ttl) {
            left -= 1;
        }
    }
}

/// `updates` holds the level changes by the number of the message they stand before, and
/// `references` the tools that a result may refer to instead of describing them.
pub(super) fn anthropic_messages(
    messages: &[Message],
    cache: Option<PromptCacheTtl>,
    updates: &HashMap<usize, ReasoningEffort>,
    references: &HashSet<&str>,
    server: &str,
) -> Result<Vec<Value>> {
    let mut turns: Vec<Turn> = Vec::new();
    let mut notes: Vec<Value> = Vec::new();
    for (at, message) in messages.iter().enumerate() {
        match message {
            Message::User(user) => {
                let part = |content: String| json!({ "type": "text", "text": content });
                let blocks = user_parts(user, part, anthropic_media)?;
                if let Some(effort) = updates.get(&at) {
                    turns.push(Turn {
                        effort: Some(*effort),
                        ..Turn::new("system", Vec::new())
                    });
                }
                push_user(&mut turns, blocks, user.ephemeral);
            }
            Message::Assistant(answer) => {
                let blocks =
                    native_blocks(answer, server).unwrap_or_else(|| assistant_blocks(answer));
                if !blocks.is_empty() {
                    turns.push(Turn::new("assistant", blocks));
                }
            }
            Message::Tool(tool) => {
                let (result, note) = tool_result(tool, references);
                notes.extend(note);
                push_user(&mut turns, vec![result], false);
                if !matches!(messages.get(at + 1), Some(Message::Tool(_))) && !notes.is_empty() {
                    push_user(&mut turns, std::mem::take(&mut notes), false);
                }
            }
        }
    }
    if let Some(ttl) = cache {
        mark_messages(&mut turns, ttl);
    }
    Ok(turns.into_iter().map(Turn::into_value).collect())
}

impl Turn {
    fn into_value(self) -> Value {
        let mut message = json!({ "role": self.role, "content": self.blocks });
        if let Some(effort) = self.effort {
            message["output_config"] = json!({ "effort": effort });
        }
        message
    }
}
