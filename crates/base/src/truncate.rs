//! Cuts for text that goes to the model or a log. Limits in bytes never split a character.

use crate::utf16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Truncation {
    pub text: String,
    pub truncated: bool,
    /// UTF-16 units that `truncate_middle` left out, lines for the other two.
    pub removed: usize,
    pub total_lines: usize,
    pub output_lines: usize,
}

impl Truncation {
    fn whole(text: &str, lines: usize) -> Self {
        Self {
            text: text.to_owned(),
            truncated: false,
            removed: 0,
            total_lines: lines,
            output_lines: lines,
        }
    }
}

/// `512B`, `1.5KB`, `2.0MB`.
pub fn format_size(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes}B"),
        1024..1_048_576 => format!("{}KB", crate::json::to_fixed(bytes as f64 / 1024.0, 1)),
        _ => format!("{}MB", crate::json::to_fixed(bytes as f64 / 1_048_576.0, 1)),
    }
}

pub fn line_count(text: &str) -> usize {
    if text.is_empty() {
        0
    } else {
        text.matches('\n').count() + 1
    }
}

/// At most the first `max` bytes.
pub fn cut_head(text: &str, max: usize) -> &str {
    &text[..text.floor_char_boundary(max)]
}

/// At most the last `max` bytes.
pub fn cut_tail(text: &str, max: usize) -> &str {
    &text[text.ceil_char_boundary(text.len().saturating_sub(max))..]
}

/// Keeps both ends of a text that exceeds `max` bytes and says how much is missing between them.
pub fn truncate_middle(text: &str, max: usize) -> Truncation {
    const MARKER_BYTES: usize = 80;
    let total_lines = line_count(text);
    if text.len() <= max {
        return Truncation::whole(text, total_lines);
    }
    let budget = max.saturating_sub(MARKER_BYTES);
    let head = cut_head(text, budget / 2);
    let tail = cut_tail(text, budget - budget / 2);
    let removed = utf16::len(text).saturating_sub(utf16::len(head) + utf16::len(tail));
    Truncation {
        text: format!("{head}\n\n[... {removed} chars omitted ...]\n\n{tail}"),
        truncated: true,
        removed,
        total_lines,
        output_lines: line_count(head) + line_count(tail),
    }
}

/// Keeps the first and the last half of `max` lines.
pub fn truncate_lines(text: &str, max: usize) -> Truncation {
    let lines: Vec<&str> = text.split('\n').collect();
    let half = (max / 2).max(1);
    // Two halves of one line each can already be the whole text.
    if lines.len() <= max.max(half * 2) {
        return Truncation::whole(text, lines.len());
    }
    let removed = lines.len() - half * 2;
    let head = lines[..half].join("\n");
    let tail = lines[lines.len() - half..].join("\n");
    Truncation {
        text: format!("{head}\n\n[... {removed} lines omitted ...]\n\n{tail}"),
        truncated: true,
        removed,
        total_lines: lines.len(),
        output_lines: half * 2,
    }
}

/// Keeps whole lines from the start, within both limits.
pub fn truncate_head(text: &str, max_lines: usize, max_bytes: usize) -> Truncation {
    let mut end = 0;
    let mut kept = 0;
    let mut total = 0;
    for line in text.split('\n') {
        // Every line counts with its line break, the last one too.
        let next = end + line.len() + 1;
        if kept == total && kept < max_lines && next <= max_bytes {
            end = next;
            kept += 1;
        }
        total += 1;
    }
    Truncation {
        text: text[..end.saturating_sub(1)].to_owned(),
        truncated: kept < total,
        removed: total - kept,
        total_lines: total,
        output_lines: kept,
    }
}
