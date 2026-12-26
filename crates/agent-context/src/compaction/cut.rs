//! Where a history can be cut so that every tool result keeps its call.

use fl_context::page_start_index;
use fl_events::Message;

use crate::sizes::message_tokens;

/// With less new history than this a summary is no smaller than what it replaces.
const MIN_COMPACTABLE_TOKENS: u64 = 400;

fn is_summary(message: &Message) -> bool {
    message
        .as_user()
        .is_some_and(|turn| turn.context_summary.is_some())
}

/// Whether there is enough history before the cut that was not summarized already. Without it a
/// chat that is still over the limit would be compacted again at once.
pub fn compactable(messages: &[Message], keep_tokens: u64) -> bool {
    if messages.len() < 2 {
        return false;
    }
    let cut = page_start_index(messages).max(deep_cut_index(messages, keep_tokens));
    let fresh = messages[..cut].iter().filter(|each| !is_summary(each));
    let tokens: u64 = fresh
        .map(|each| message_tokens(std::slice::from_ref(each)))
        .sum();
    tokens >= MIN_COMPACTABLE_TOKENS
}

/// A cut inside the current page that keeps about `keep_tokens`. What stays starts with an answer
/// of the model.
pub(crate) fn deep_cut_index(messages: &[Message], keep_tokens: u64) -> usize {
    let mut kept = 0;
    let mut index = messages.len();
    while index > 1 {
        let cost = message_tokens(&messages[index - 1..index]);
        if kept + cost > keep_tokens && index < messages.len() {
            break;
        }
        kept += cost;
        index -= 1;
    }
    let answer = |message: &Message| message.as_assistant().is_some();
    if let Some(at) = messages[index..].iter().position(answer) {
        return (index + at).max(1);
    }
    let last = messages.iter().rposition(|each| each.as_tool().is_none());
    last.filter(|at| *at > 0).unwrap_or(messages.len())
}

/// A cut near the middle by tokens: the older half is summarized, the newer one stays as it is.
/// Zero means that there is none.
pub(crate) fn half_cut_index(messages: &[Message]) -> usize {
    if messages.len() < 2 {
        return 0;
    }
    let costs: Vec<u64> = messages.chunks(1).map(message_tokens).collect();
    let half = (costs.iter().sum::<u64>() / 2).max(1);
    let mut seen = 0;
    let reached = costs.iter().position(|cost| {
        seen += cost;
        seen >= half
    });
    let split = reached.map_or(1, |at| at + 1).min(messages.len() - 1);
    // The answer with its results goes to the older half as a whole.
    let not_a_result = |message: &Message| message.as_tool().is_none();
    if let Some(at) = messages[split..].iter().position(not_a_result) {
        return split + at;
    }
    // Only results follow, so the cut goes back to the message before them.
    messages[..split]
        .iter()
        .rposition(not_a_result)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use fl_events::{AssistantMessage, ToolMessage, UserMessage};

    use super::*;

    fn history(roles: &str) -> Vec<Message> {
        let content = "word ".repeat(80);
        roles
            .chars()
            .map(|role| match role {
                'u' => UserMessage {
                    content: content.clone(),
                    ..UserMessage::default()
                }
                .into(),
                'a' => AssistantMessage {
                    content: content.clone(),
                    ..Default::default()
                }
                .into(),
                _ => ToolMessage {
                    content: content.clone(),
                    ..Default::default()
                }
                .into(),
            })
            .collect()
    }

    #[test]
    fn a_cut_never_parts_a_call_from_its_results() {
        assert_eq!(half_cut_index(&history("u")), 0);
        assert_eq!(half_cut_index(&history("uata")), 3);
        assert_eq!(half_cut_index(&history("uatttt")), 1);
        assert_eq!(half_cut_index(&history("uatatat")), 5);

        assert_eq!(deep_cut_index(&history("uatatat"), 250), 5);
        assert_eq!(deep_cut_index(&history("uatatat"), 1), 5);
        assert_eq!(deep_cut_index(&history("uatatat"), 100_000), 1);
        assert_eq!(deep_cut_index(&history("u"), 100), 1);
    }
}
