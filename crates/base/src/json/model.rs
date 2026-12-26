use serde_json::Value;

use super::repair::{close_truncated, escape_control_chars};
use crate::Result;
use crate::strings::trim;

/// The arguments of a tool call as a value. Text is read as JSON, with raw control characters
/// repaired and, when `allow_truncated`, a missing end closed. What cannot be read stays as it is.
pub fn parse_tool_args(input: Value, allow_truncated: bool) -> Value {
    let Value::String(source) = &input else {
        return input;
    };
    let text = trim(source);
    if text.is_empty() {
        return input;
    }
    let escaped = escape_control_chars(text);
    let parsed = super::parse(text)
        .or_else(|_| super::parse(&escaped))
        .ok()
        .or_else(|| {
            allow_truncated.then(|| close_truncated(text).or_else(|| close_truncated(&escaped)))?
        });
    let parsed = match parsed {
        Some(Value::String(inner)) => super::parse(&inner).unwrap_or(Value::String(inner)),
        Some(value) => value,
        None => return input,
    };
    if parsed.is_null() { input } else { parsed }
}

/// A list of exactly one object becomes that object. One of several calls is never picked.
pub fn unwrap_tool_object(value: Value) -> Value {
    match value {
        Value::Array(mut items) if items.len() == 1 && items[0].is_object() => items.remove(0),
        value => value,
    }
}

/// Reads a model's answer that is JSON, or one Markdown code block of JSON and nothing else. The
/// data itself is never repaired.
pub fn parse_model_json(text: &str) -> Result<Value> {
    super::parse(trim(text)).or_else(|error| match single_code_block(text) {
        Some(code) => super::parse(&code),
        None => Err(error),
    })
}

/// The code of a document that is a single fenced block without a language or with `json`.
fn single_code_block(text: &str) -> Option<String> {
    let mut lines = text.lines().skip_while(|line| line.trim().is_empty());
    let (fence, info) = open_fence(lines.next()?)?;
    if !matches!(info, "" | "json") {
        return None;
    }
    let mut code = String::new();
    for line in lines.by_ref() {
        if closes(line, fence) {
            return lines.all(|line| line.trim().is_empty()).then_some(code);
        }
        code.push_str(line);
        code.push('\n');
    }
    // CommonMark closes an open block at the end of the document.
    Some(code)
}

/// The fence that starts a block, and its info string.
fn open_fence(line: &str) -> Option<(&str, &str)> {
    let start = unindent(line)?;
    let marker = start
        .chars()
        .next()
        .filter(|char| matches!(char, '`' | '~'))?;
    let info = start.trim_start_matches(marker);
    let fence = &start[..start.len() - info.len()];
    let is_code_span = marker == '`' && info.contains('`');
    (fence.len() >= 3 && !is_code_span).then_some((fence, info.trim()))
}

fn closes(line: &str, fence: &str) -> bool {
    let marker = &fence[..1];
    unindent(line)
        .map(str::trim_end)
        .is_some_and(|line| line.len() >= fence.len() && line.replace(marker, "").is_empty())
}

/// A line whose indent is too small to make it a code block by itself.
fn unindent(line: &str) -> Option<&str> {
    let start = line.trim_start_matches(' ');
    (line.len() - start.len() < 4).then_some(start)
}
