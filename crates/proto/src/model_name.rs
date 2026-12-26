//! A readable name for a model id.

use crate::check::is_space;

const ACRONYMS: [&str; 19] = [
    "glm", "gpt", "llm", "ai", "api", "vl", "vlm", "moe", "it", "oss", "tts", "asr", "ocr", "sdk",
    "fp8", "fp16", "mxfp4", "awq", "gguf",
];

fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// "4" or "4.5".
fn number(text: &str) -> bool {
    match text.split_once('.') {
        Some((whole, part)) => digits(whole) && digits(part),
        None => digits(text),
    }
}

/// `letter` followed by a number, in either case.
fn tagged(text: &str, letter: char) -> bool {
    text.strip_prefix([letter, letter.to_ascii_uppercase()])
        .is_some_and(number)
}

/// Release stamps (20250929 or 2025-09-29) at the end name a snapshot, not a model.
fn without_date(parts: &mut Vec<&str>) {
    let count = parts.len();
    let stamp = |text: &str, size: usize| text.len() == size && digits(text);
    if count > 3
        && stamp(parts[count - 3], 4)
        && parts[count - 3].starts_with("20")
        && stamp(parts[count - 2], 2)
        && stamp(parts[count - 1], 2)
    {
        parts.truncate(count - 3);
    } else if count > 1 && stamp(parts[count - 1], 8) && parts[count - 1].starts_with("20") {
        parts.truncate(count - 1);
    }
}

fn capitalised(part: &str) -> String {
    let lower = part.to_lowercase();
    if ACRONYMS.contains(&lower.as_str()) {
        return lower.to_uppercase();
    }
    if tagged(part, 'v') {
        return part.to_uppercase();
    }
    if tagged(&lower, 'k') {
        return format!("K{}", &part[1..]);
    }
    if number(part) {
        return part.to_owned();
    }
    if part.strip_suffix(['b', 'B']).is_some_and(digits) {
        return part.to_uppercase();
    }
    if part.bytes().any(|b| b.is_ascii_uppercase()) {
        return part.to_owned();
    }
    let mut chars = lower.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// "anthropic/claude-opus-4-5-20250929" reads "Claude Opus 4.5".
pub fn format_model_name(id: &str) -> String {
    let raw = id
        .strip_prefix('~')
        .unwrap_or(id)
        .split('/')
        .rfind(|s| !s.is_empty())
        .unwrap_or(id);
    let mut parts: Vec<&str> = raw
        .split(|c: char| c == '-' || c == '_' || is_space(c))
        .filter(|s| !s.is_empty())
        .collect();
    without_date(&mut parts);
    let mut merged: Vec<String> = Vec::new();
    for part in parts {
        match merged.last_mut() {
            Some(last)
                if part.len() == 1
                    && digits(part)
                    && (number(last) || tagged(last, 'k') || tagged(last, 'v')) =>
            {
                last.push('.');
                last.push_str(part);
            }
            _ => merged.push(part.to_owned()),
        }
    }
    merged
        .iter()
        .map(|part| capitalised(part))
        .collect::<Vec<_>>()
        .join(" ")
}
