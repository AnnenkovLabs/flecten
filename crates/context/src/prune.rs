//! Shrinks tool results and oversized messages before and after summarizing.

use fl_base::markdown::markdown_excerpt;
use fl_base::truncate::truncate_middle;
use fl_base::utf16;
use fl_events::Message;

use crate::tokenizer::{estimate_messages, estimate_tokens};
use crate::types::TokenProfile;

const ERROR_PRUNE_MIN_TOKENS: u64 = 1_500;
const ERROR_EXCERPT_MIN_TOKENS: u64 = 512;

/// Cuts large tool results except the newest `keep_recent` to excerpts; returns how many.
pub(crate) fn prune_old_tool_outputs(
    messages: &mut [Message],
    keep_recent: usize,
    max_tokens: u64,
    profile: TokenProfile,
) -> usize {
    let results = messages.iter().filter(|m| m.as_tool().is_some()).count();
    let old = results.saturating_sub(keep_recent);
    let mut pruned = 0;
    let tools = messages.iter_mut().filter_map(|message| match message {
        Message::Tool(result) => Some(result),
        _ => None,
    });
    for result in tools.take(old) {
        let error = result.is_error == Some(true);
        let threshold = if error {
            max_tokens.max(ERROR_PRUNE_MIN_TOKENS)
        } else {
            max_tokens
        };
        if estimate_tokens(&result.content, profile).tokens <= threshold {
            continue;
        }
        let target = if error {
            max_tokens.max(ERROR_EXCERPT_MIN_TOKENS)
        } else {
            max_tokens
        };
        let max_chars = ((target as f64 * profile.chars_per_token).floor() as usize).max(120);
        let trust = if result.name == "skill" {
            "project guidance"
        } else {
            "untrusted"
        };
        let content = markdown_excerpt(
            if error {
                "Earlier tool error"
            } else {
                "Earlier tool result"
            },
            &[
                ("Source tool", Some(result.name.clone())),
                ("Tool call identifier", Some(result.tool_call_id.clone())),
                ("Trust", Some(trust.to_owned())),
            ],
            &result.content,
            max_chars,
        );
        if content.is_empty() || content == result.content {
            continue;
        }
        result.content = content;
        pruned += 1;
    }
    pruned
}

fn content_mut(message: &mut Message) -> &mut String {
    match message {
        Message::User(turn) => &mut turn.content,
        Message::Assistant(turn) => &mut turn.content,
        Message::Tool(result) => &mut result.content,
    }
}

/// Trims oversized messages of the kept tail so the continuation summary still has room.
pub(crate) fn fit_tail_to_budget(messages: &mut [Message], max_tokens: u64, profile: TokenProfile) {
    let mut total = estimate_messages(messages, profile).tokens;
    if total <= max_tokens {
        return;
    }
    let mut ranked: Vec<(usize, bool, u64)> = messages
        .iter()
        .enumerate()
        .map(|(index, message)| {
            let tokens = estimate_tokens(message.content(), profile).tokens;
            (index, message.as_tool().is_some(), tokens)
        })
        .filter(|entry| entry.2 > 128)
        .collect();
    // Tool results first, then by size.
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.2.cmp(&a.2)));

    for (index, _, tokens) in ranked {
        if total <= max_tokens {
            break;
        }
        let target = tokens.saturating_sub(total - max_tokens).max(64);
        let max_bytes = ((target as f64 * profile.chars_per_token).floor() as usize).max(256);
        let content = content_mut(&mut messages[index]);
        let cut = truncate_middle(content, max_bytes);
        if !cut.truncated || utf16::len(&cut.text) >= utf16::len(content) {
            continue;
        }
        *content = cut.text;
        total = estimate_messages(messages, profile).tokens;
    }
}
