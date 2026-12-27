//! Roles come from each producer's stored schema; tool results and assistant prose are excluded
//! from the words of the user.

use fl_base::time::parse_iso;
use fl_proto_services::twin::TwinSourceId;
use serde_json::Value;

use crate::records::{self, Chat, Codex, Content, Message, filled, read};

fn plain(content: Content, types: &str) -> Vec<String> {
    match content {
        Content::Text(text) => vec![text],
        Content::Blocks(blocks) => blocks
            .into_iter()
            .filter(|block| block.kind == types)
            .filter_map(|block| block.text.filter(|text| !text.is_empty()))
            .collect(),
    }
}

/// Elements a program puts into the text of a user record on its own, as it writes them.
const CLAUDE_ELEMENTS: [&str; 9] = [
    "system-reminder",
    "command-name",
    "command-message",
    "command-args",
    "local-command-caveat",
    "local-command-stdout",
    "bash-input",
    "bash-stdout",
    "task-notification",
];
const CODEX_ELEMENTS: [&str; 8] = [
    "environment_context",
    "user_instructions",
    "turn_aborted",
    "user_shell_command",
    "subagent_notification",
    "goal_context",
    "collaboration_mode",
    "skill",
];

/// What is left of `text` after the elements of the program at its start.
fn after_elements(text: String, elements: &[&str]) -> String {
    let mut rest = text.as_str();
    loop {
        let trimmed = rest.trim_start();
        let name = elements.iter().find(|name| {
            trimmed
                .strip_prefix('<')
                .and_then(|after| after.strip_prefix(**name))
                .is_some_and(|after| after.starts_with('>') || after.starts_with(' '))
        });
        let Some(name) = name else {
            break;
        };
        let close = format!("</{name}>");
        let Some((_, after)) = trimmed.split_once(&close) else {
            break;
        };
        rest = after;
    }
    if rest.len() == text.len() {
        return text;
    }
    rest.trim_start().to_owned()
}

/// The moment a record was written, from the time field of its producer.
pub(crate) fn recorded_at(value: &Value) -> Option<i64> {
    let fields = [&value["timestamp"], &value["ts"], &value["time"]["created"]];
    fields.into_iter().find_map(|at| match at {
        Value::String(text) => parse_iso(text),
        // Seconds are smaller than any moment in milliseconds after 1973.
        Value::Number(number) => number.as_f64().map(|at| {
            let scale = if at < 1e11 { 1000.0 } else { 1.0 };
            (at * scale) as i64
        }),
        _ => None,
    })
}

fn chat(value: &Value, kind: &str) -> Option<Chat> {
    read::<Chat>(value).filter(|record| record.kind == kind)
}

/// Whether a record marks the whole file as a subagent or service session.
pub(crate) fn is_auxiliary(id: TwinSourceId, value: &Value) -> bool {
    let side = |kind| {
        chat(value, kind).is_some_and(|r| r.is_sidechain == Some(true) || filled(&r.agent_id))
    };
    match id {
        TwinSourceId::Codex => records::codex_subagent(value),
        TwinSourceId::Omp => records::pi_subagent(value),
        TwinSourceId::Claude => side("user"),
        TwinSourceId::Commandcode => side("message"),
        _ => false,
    }
}

fn codex_message(value: &Value, role: &str) -> Option<records::CodexMessage> {
    let record = read::<Codex>(value)?;
    let payload = record.payload;
    (record.kind == "response_item" && payload.kind == "message" && payload.role == role)
        .then_some(payload)
}

fn codex_words(value: &Value) -> Vec<String> {
    let Some(payload) = codex_message(value, "user") else {
        return Vec::new();
    };
    if let Some(meta) = &payload.internal_chat_message_metadata_passthrough {
        let other_kind = meta
            .content_item_kinds
            .as_ref()
            .is_some_and(|kinds| !kinds.iter().any(|kind| kind == "user.text"));
        let from_others = meta.content_item_metadata.as_ref().is_some_and(|items| {
            !items.is_empty()
                && !items
                    .iter()
                    .any(|item| item.provenance.as_ref().is_some_and(|p| p.kind == "user"))
        });
        if other_kind || from_others {
            return Vec::new();
        }
    }
    plain(Content::Blocks(payload.content), "input_text")
        .into_iter()
        // Old sessions carry no marks, only the wrapping that Codex itself writes.
        .filter(|text| !text.starts_with("# AGENTS.md instructions"))
        .map(|text| after_elements(text, &CODEX_ELEMENTS))
        .collect()
}

fn claude_words(record: Chat) -> Option<Content> {
    let ok = record.is_meta != Some(true)
        && record.is_sidechain != Some(true)
        && !filled(&record.agent_id)
        && !filled(&record.source_tool_assistant_uuid)
        && record
            .user_type
            .as_deref()
            .is_none_or(|kind| kind == "external")
        && record.is_compact_summary != Some(true)
        && record.is_visible_in_transcript_only != Some(true)
        && record
            .origin
            .as_ref()
            .is_none_or(|origin| origin["kind"] == "human")
        && !record.message.machine()
        && record.message.role == "user";
    ok.then_some(record.message.content)
}

fn pi_words(record: Chat) -> Option<Content> {
    let ok = record.is_meta != Some(true)
        && record.synthetic != Some(true)
        && !record.message.machine()
        && record.message.role == "user";
    ok.then_some(record.message.content)
}

fn command_code_words(record: Chat) -> Option<Content> {
    let automated = record.meta.as_ref().is_some_and(|meta| {
        meta.is_automated == Some(true)
            || meta.is_meta == Some(true)
            || meta.is_summary == Some(true)
            || meta
                .source
                .as_deref()
                .is_some_and(|source| source != "user")
    });
    let ok = !automated
        && record.is_meta != Some(true)
        && record.is_sidechain != Some(true)
        && record.is_automated != Some(true)
        && record.is_summary != Some(true)
        && !filled(&record.agent_id)
        && !record.message.machine()
        && record.message.role == "user";
    ok.then_some(record.message.content)
}

fn words(content: Option<Content>) -> Vec<String> {
    content
        .map(|content| plain(content, "text"))
        .unwrap_or_default()
}

/// What the person typed in one stored record.
pub fn user_words(id: TwinSourceId, value: &Value) -> Vec<String> {
    use TwinSourceId::*;
    match id {
        Codex => codex_words(value),
        Claude => words(chat(value, "user").and_then(claude_words))
            .into_iter()
            // The mark Claude Code leaves where the person stopped it.
            .filter(|text| {
                !matches!(
                    text.as_str(),
                    "[Request interrupted by user]" | "[Request interrupted by user for tool use]"
                )
            })
            .map(|text| after_elements(text, &CLAUDE_ELEMENTS))
            .collect(),
        Omp => words(chat(value, "message").and_then(pi_words)),
        Commandcode => words(chat(value, "message").and_then(command_code_words)),
        Flecten => records::own_words(value).into_iter().collect(),
        Kilo | Deepseek | Cursor | Hermes => words(
            read::<Message>(value)
                .filter(|m| !m.machine() && m.role == "user")
                .map(|m| m.content),
        ),
        Opencode => Vec::new(),
    }
}

fn finished_text(value: &Value) -> Option<String> {
    (value["type"] == "message.finished")
        .then(|| value["text"].as_str().map(str::to_owned))
        .flatten()
}

/// Preceding assistant text supplies the object of a reaction, never authority for a trait.
pub fn assistant_words(id: TwinSourceId, value: &Value) -> Vec<String> {
    use TwinSourceId::*;
    let spoken = |message: Message| match message.role.as_str() {
        "assistant" => plain(message.content, "text"),
        _ => Vec::new(),
    };
    match id {
        Flecten => finished_text(&value["event"])
            .or_else(|| finished_text(value))
            .into_iter()
            .collect(),
        Codex => codex_message(value, "assistant")
            .map(|p| plain(Content::Blocks(p.content), "output_text"))
            .unwrap_or_default(),
        Claude | Omp | Commandcode => read::<Chat>(value)
            .map(|r| spoken(r.message))
            .unwrap_or_default(),
        _ => read::<Message>(value).map(spoken).unwrap_or_default(),
    }
}

/// The records of one document: an array, an export with `messages`, or the value itself.
pub(crate) fn json_documents(value: &Value) -> Vec<&Value> {
    match value.as_array().or_else(|| value["messages"].as_array()) {
        Some(items) => items.iter().collect(),
        None => vec![value],
    }
}
