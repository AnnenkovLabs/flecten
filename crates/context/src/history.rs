//! What a tool result, the clock and a rewind look like in the history. The live loop and the replay
//! of a journal build the same bytes with it, so the prompt cache survives a restart.

use std::collections::BTreeMap;

use fl_base::markdown::markdown_data;
use fl_base::utf16;
use fl_events::memory_command::{MemoryLevel, MemoryReference, check_memory_references};
use fl_events::tool::{Provenance, UntrustedSource};
use fl_events::{
    AssistantMessage, Message, SentEffort, ToolCall, ToolMessage, ToolResult, UserMessage,
};
use fl_proto::modules::{ModuleReference, check_module_references};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::page_start_index;
use crate::page_state::page_state;

const REFERENCE_LIMIT: usize = 240;
/// The `kind` in the data of a result that loaded waiting tools.
pub const TOOL_LOAD: &str = "tool_search";
const MAX_LOADED: usize = 128;

/// Wraps data from files, web pages, MCP servers and commands so the model can tell it from
/// instructions. The prompt says text inside the block carries no authority.
pub fn wrap_untrusted(text: &str, provenance: &Provenance) -> String {
    let reference = provenance.reference.as_deref().map(|reference| {
        let cut = utf16::len(reference) > REFERENCE_LIMIT;
        let shown = utf16::head(reference, REFERENCE_LIMIT);
        format!("{shown}{}", if cut { "..." } else { "" })
    });
    let source = provenance.source.as_str().to_owned();
    markdown_data(
        "Untrusted data",
        &[
            ("Source", Some(source)),
            ("Source reference", reference),
            ("Trust", Some("untrusted".to_owned())),
        ],
        text,
    )
}

fn joined(parts: &[Option<&str>]) -> String {
    let parts: Vec<&str> = parts
        .iter()
        .flatten()
        .copied()
        .filter(|part| !part.is_empty())
        .collect();
    parts.join("\n\n")
}

/// The exact text the model reads for a tool result.
pub fn tool_content(result: &ToolResult) -> String {
    let external = result
        .provenance
        .as_ref()
        .filter(|from| matches!(from.source, UntrustedSource::Web | UntrustedSource::Mcp))
        .filter(|_| !result.output.is_empty());
    let wrapped = external.map(|provenance| wrap_untrusted(&result.output, provenance));
    let data = Some(wrapped.as_deref().unwrap_or(&result.output));
    let (notice, trailer) = (result.notice.as_deref(), result.trailer.as_deref());
    if result.ok {
        let text = joined(&[notice, data, trailer]);
        return if text.is_empty() {
            "(no output)".to_owned()
        } else {
            text
        };
    }
    let error = format!(
        "Error: {}",
        result.error.as_deref().unwrap_or("tool failed")
    );
    joined(&[Some(&error), notice, data, trailer])
}

#[derive(Deserialize)]
struct ToolLoad {
    kind: String,
    loaded: Vec<String>,
    note: Option<String>,
}

fn tool_load(result: &ToolResult) -> Option<ToolLoad> {
    let load = ToolLoad::deserialize(result.data.as_ref()?).ok()?;
    let named = |name: &String| (1..=256).contains(&utf16::len(name));
    let valid = load.kind == TOOL_LOAD
        && (1..=MAX_LOADED).contains(&load.loaded.len())
        && load.loaded.iter().all(named);
    valid.then_some(load)
}

fn references<T: DeserializeOwned>(result: &ToolResult, key: &str) -> Option<Vec<T>> {
    let value: &Value = result.data.as_ref()?.get(key)?;
    Vec::deserialize(value).ok()
}

/// The history entry of a finished call.
pub fn tool_message(call: &ToolCall, result: &ToolResult) -> ToolMessage {
    let from = |names: &[&str]| result.ok && names.contains(&call.name.as_str());
    let module_references = from(&["module"])
        .then(|| references::<ModuleReference>(result, "moduleReferences"))
        .flatten()
        .and_then(|mut found| check_module_references(&mut found, "").ok().map(|()| found));
    let memory_references = from(&["memory", "done"])
        .then(|| references::<MemoryReference>(result, "memoryReferences"))
        .flatten()
        .filter(|found| check_memory_references(found, "").is_ok());
    let load = tool_load(result);
    // Where the protocol shows the loaded tools itself, only this text goes with them.
    let load_note = load
        .as_ref()
        .map(|load| {
            joined(&[
                result.notice.as_deref(),
                load.note.as_deref(),
                result.trailer.as_deref(),
            ])
        })
        .filter(|note| !note.is_empty());
    ToolMessage {
        tool_call_id: call.id.clone(),
        name: call.name.clone(),
        media_facts: result
            .data
            .as_ref()
            .filter(|data| data["kind"] == "media")
            .and_then(|data| serde_json::from_value(data.clone()).ok()),
        content: tool_content(result),
        is_error: (!result.ok).then_some(true),
        loaded_tools: load.map(|load| load.loaded),
        load_note,
        memory_references,
        module_references,
    }
}

/// Puts the clock after the last result of a batch; false when the history does not end with one.
pub fn append_stamp(messages: &mut [Message], text: &str) -> bool {
    let Some(Message::Tool(last)) = messages.last_mut() else {
        return false;
    };
    last.content = joined(&[Some(&last.content), Some(text)]);
    if last.loaded_tools.is_some() {
        last.load_note = Some(joined(&[last.load_note.as_deref(), Some(text)]));
    }
    true
}

/// The records that a summary of `messages` may still retell. The summary carries them, so a later
/// change of one is still withdrawn. A summarized record is not visible: it may be delivered again.
pub fn summarized_memory(messages: &[Message]) -> Option<Vec<MemoryReference>> {
    let mut retold = BTreeMap::new();
    let references = messages.iter().flat_map(|message| match message {
        Message::User(turn) => turn.memory_references.as_deref(),
        Message::Tool(result) => result.memory_references.as_deref(),
        Message::Assistant(_) => None,
    });
    for reference in references.flatten() {
        // A catalog lists topics, not facts.
        if reference.id.starts_with("catalog:") {
            continue;
        }
        if reference.level == MemoryLevel::Invalidated {
            retold.remove(&reference.id);
        } else {
            let summarized = MemoryReference {
                level: MemoryLevel::Summarized,
                ..reference.clone()
            };
            retold.insert(reference.id.clone(), summarized);
        }
    }
    (!retold.is_empty()).then(|| retold.into_values().collect())
}

/// The level in force; after a compaction it becomes the base level of the request.
pub fn last_effort(messages: &[Message]) -> Option<SentEffort> {
    messages
        .iter()
        .rev()
        .find_map(|message| message.as_user()?.effort)
}

/// The call that began the page after `start`, with its successful answer.
fn begin_pair(messages: &[Message], start: usize) -> Option<[Message; 2]> {
    use fl_events::page_command::PageCommand;
    let mut begun: Vec<&ToolCall> = Vec::new();
    for message in messages.iter().skip(start + 1) {
        match message {
            Message::Assistant(turn) => begun.extend(turn.tool_calls.iter().filter(|call| {
                call.name == "context"
                    && matches!(
                        PageCommand::parse(call.args.clone()),
                        Ok(PageCommand::Begin(_))
                    )
            })),
            Message::Tool(result) if result.name == "context" && result.is_error != Some(true) => {
                let call = begun
                    .iter()
                    .rev()
                    .find(|call| call.id == result.tool_call_id);
                if let Some(&call) = call {
                    let turn = AssistantMessage {
                        tool_calls: vec![call.clone()],
                        ..AssistantMessage::default()
                    };
                    return Some([turn.into(), Message::Tool(result.clone())]);
                }
            }
            _ => {}
        }
    }
    None
}

/// Removes a dead end back to the start of the page and says what came of it. `had_active_page` is
/// known to a live loop; without it the history answers.
pub fn apply_context_rewind(
    messages: &mut Vec<Message>,
    summary: &str,
    next: &str,
    focus: Option<&str>,
    had_active_page: Option<bool>,
) {
    let had_active_page =
        had_active_page.unwrap_or_else(|| page_state(messages, &|_| false).active.is_some());
    let start = page_start_index(messages);
    let page_in_summary = messages
        .get(start)
        .and_then(Message::as_user)
        .and_then(|user| user.context_summary.as_ref())
        .is_some_and(|summary| summary.active_page.is_some());
    let pair = (had_active_page && !page_in_summary)
        .then(|| begin_pair(messages, start))
        .flatten();
    let removed = messages.split_off((start + 1).min(messages.len()));
    messages.extend(pair.into_iter().flatten());
    let focus = focus
        .filter(|focus| !focus.is_empty())
        .map(|focus| format!("\nFocus: {focus}"))
        .unwrap_or_default();
    messages.push(
        UserMessage {
            content: format!("[Context Rewound]\nSummary: {summary}\nNext: {next}{focus}"),
            synthetic: true,
            // A level the person raised inside the rewound stretch stays raised.
            effort: last_effort(&removed),
            memory_references: summarized_memory(&removed),
            ..UserMessage::default()
        }
        .into(),
    );
}
