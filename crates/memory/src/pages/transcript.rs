//! The history as the summarizer reads it, cut to its input budget.

use fl_base::json::stringify;
use fl_base::markdown::{markdown_code, markdown_value};
use fl_base::utf16;
use fl_events::Message;

const MAX_CHUNKS: usize = 4;

fn excerpt(text: &str, limit: usize) -> String {
    let length = utf16::len(text);
    if length <= limit {
        return text.to_owned();
    }
    let room = limit.saturating_sub(80);
    let (head, tail) = (room.div_ceil(2), room / 2);
    format!(
        "{}\n[... {} characters omitted; inspect the archived transcript ...]\n{}",
        utf16::head(text, head),
        length - head - tail,
        utf16::tail(text, tail)
    )
}

fn message_text(message: &Message) -> String {
    match message {
        Message::User(turn) => {
            let Some(words) = &turn.memory_source else {
                return format!("## Conversation context\n\n{}", turn.content);
            };
            let original = if *words == turn.content {
                String::new()
            } else {
                format!("\n\nOriginal user evidence (verbatim):\n{words}")
            };
            format!("## User message\n\n{}{original}", turn.content)
        }
        Message::Assistant(turn) => {
            let mut text = "## Assistant message".to_owned();
            if !turn.content.is_empty() {
                text += &format!("\n\n{}", turn.content);
            }
            for call in &turn.tool_calls {
                let args = match &call.args {
                    serde_json::Value::Null => "{}".to_owned(),
                    args => stringify(args),
                };
                text += &format!(
                    "\n\n### Tool call\n\n- Name: {}\n- Tool call identifier: {}\n\nArguments:\n\n{}",
                    markdown_value(&call.name),
                    markdown_value(&call.id),
                    markdown_code(&args, "json")
                );
            }
            text
        }
        Message::Tool(result) => {
            let status = if result.is_error == Some(true) {
                "failure"
            } else {
                "success"
            };
            format!(
                "## Tool result\n\n- Name: {}\n- Status: {}\n- Tool call identifier: {}\n\n{}",
                markdown_value(&result.name),
                markdown_value(status),
                markdown_value(&result.tool_call_id),
                result.content
            )
        }
    }
}

/// All content fits when the budget permits it; otherwise every message gets an equal excerpt.
pub fn page_transcript(messages: &[Message], max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let rendered: Vec<String> = messages.iter().map(message_text).collect();
    let full = rendered.join("\n\n");
    if utf16::len(&full) <= max_chars {
        return full;
    }
    // shortcut: equal excerpts cannot pick the important records; completed pages skip the model
    // and interrupted ones keep a full archive.
    let separators = rendered.len().saturating_sub(1) * 2;
    let each = max_chars.saturating_sub(separators) / rendered.len().max(1);
    let cut = if each < 160 {
        excerpt(&full, max_chars)
    } else {
        let parts: Vec<String> = rendered.iter().map(|text| excerpt(text, each)).collect();
        parts.join("\n\n")
    };
    utf16::head(&cut, max_chars).to_owned()
}

/// Splits a long span into up to four chronological chunks, so that the summarizer can roll them
/// up instead of cutting every message at once.
pub fn split_summary_chunks(messages: &[Message], max_chars: usize) -> Vec<&[Message]> {
    if messages.is_empty() || max_chars == 0 {
        return Vec::new();
    }
    let lengths: Vec<usize> = messages
        .iter()
        .map(|m| utf16::len(&message_text(m)))
        .collect();
    let full = lengths.iter().sum::<usize>() + (lengths.len() - 1) * 2;
    if full <= max_chars || messages.len() == 1 {
        return vec![messages];
    }
    let mut chunks = Vec::new();
    let (mut from, mut chars) = (0, 0);
    for (index, message) in messages.iter().enumerate() {
        let length = lengths[index] + if index > from { 2 } else { 0 };
        // Tool results stay with the assistant turn before them.
        let may_break = index > from && !matches!(message, Message::Tool(_));
        if may_break && chars + length > max_chars && chunks.len() < MAX_CHUNKS - 1 {
            chunks.push(&messages[from..index]);
            (from, chars) = (index, 0);
        }
        chars += length;
    }
    chunks.push(&messages[from..]);
    chunks
}
