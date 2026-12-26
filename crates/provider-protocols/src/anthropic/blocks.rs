//! The blocks of an answer: the calls in them, and the form in which they go back.

use fl_base::Result;
use fl_base::strings::trim;
use fl_provider_wire::tool_argument_object;
use serde_json::{Value, json};

use crate::fields::JsonObject;

pub(super) enum Content {
    Text(String),
    Thinking {
        text: String,
        signature: String,
    },
    Redacted(String),
    Call {
        id: String,
        name: String,
        arguments: String,
    },
}

pub(super) struct Block {
    pub index: u64,
    pub content: Content,
}

/// A call that is whole.
pub(super) struct ToolUse<'a> {
    order: usize,
    index: u64,
    pub id: &'a str,
    pub name: &'a str,
    pub input: JsonObject,
}

fn call_arguments(arguments: &str) -> Result<JsonObject> {
    let arguments = Some(trim(arguments)).filter(|text| !text.is_empty());
    tool_argument_object(arguments.unwrap_or("{}").into())
}

/// The calls in the order in which they ended. An answer that was cut off can end inside a
/// call, which is not safe to run.
pub(super) fn tool_uses<'a>(
    blocks: &'a [Block],
    ended: &[u64],
    is_cut: bool,
) -> Result<Vec<ToolUse<'a>>> {
    let mut calls = Vec::new();
    for Block { index, content } in blocks {
        let Content::Call {
            id,
            name,
            arguments,
        } = content
        else {
            continue;
        };
        let end = ended.iter().position(|ended| ended == index);
        if end.is_none() && (is_cut || name.is_empty()) {
            continue;
        }
        let input = match call_arguments(arguments) {
            Ok(input) => input,
            Err(_) if is_cut => continue,
            Err(error) => return Err(error),
        };
        let order = end.unwrap_or(usize::MAX);
        calls.push(ToolUse {
            order,
            index: *index,
            id,
            name,
            input,
        });
    }
    calls.sort_by_key(|call| call.order);
    Ok(calls)
}

/// The blocks by their index, as the next request sends them back.
pub(super) fn native_blocks(blocks: &[Block], calls: Vec<ToolUse<'_>>) -> Vec<Value> {
    let calls = calls.into_iter().map(|call| {
        let ToolUse {
            index,
            id,
            name,
            input,
            ..
        } = call;
        let block = json!({ "type": "tool_use", "id": id, "name": name, "input": input });
        (index, block)
    });
    let others = blocks.iter().filter_map(|block| {
        let value = match &block.content {
            Content::Text(text) if !text.is_empty() => json!({ "type": "text", "text": text }),
            Content::Thinking { text, signature } if !signature.is_empty() => {
                json!({ "type": "thinking", "thinking": text, "signature": signature })
            }
            Content::Redacted(data) => json!({ "type": "redacted_thinking", "data": data }),
            _ => return None,
        };
        Some((block.index, value))
    });
    let mut blocks: Vec<(u64, Value)> = calls.chain(others).collect();
    blocks.sort_by_key(|(index, _)| *index);
    blocks.into_iter().map(|(_, block)| block).collect()
}
