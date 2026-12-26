//! The last resort when a request is too long and there is nothing to summarize, such as one huge
//! message: bodies are cut in place.

use fl_base::hash::stable_id;
use fl_base::truncate::truncate_middle;
use fl_base::{Result, utf16};
use fl_events::{Message, UserMessage};
use fl_ports::ToolContext;

use crate::history::ChatHistory;
use crate::logs::{LogFile, known_pointer, write_logs};
use crate::microcompact::{MicrocompactOptions, apply, excerpt, plan, set_messages};
use crate::sizes::text_tokens;

const MIN_TARGET_TOKENS: u64 = 512;
const SMALL_TOKENS: u64 = 256;
const SMALL_CHARS: usize = 512;

/// Cuts tool results and then the largest messages until the texts have about `target` tokens.
/// False when nothing could be cut.
pub(crate) async fn emergency_shrink(
    history: &ChatHistory,
    target: u64,
    context: &ToolContext,
) -> Result<bool> {
    let everything = MicrocompactOptions {
        keep_tools: 0,
        keep_images: Some(0),
        ..MicrocompactOptions::emergency()
    };
    let first = plan(&history.messages(), &everything);
    let freed = apply(history, &first, &context.log_dir, &context.secrets).await?;
    let mut changed = freed.tools > 0 || freed.images > 0;
    let goal = target.max(MIN_TARGET_TOKENS);

    let messages = history.messages();
    let sizes: Vec<u64> = messages
        .iter()
        .map(|each| text_tokens(each.content()))
        .collect();
    let mut total: u64 = sizes.iter().sum();
    let mut order: Vec<usize> = (0..messages.len())
        .filter(|&at| sizes[at] > SMALL_TOKENS)
        .collect();
    // Results of tools first, then by size.
    order.sort_by_key(|&at| {
        let result = messages[at].as_tool().is_some();
        (!result, std::cmp::Reverse(sizes[at]))
    });

    let mut short = Vec::new();
    let mut logs = Vec::new();
    for at in order {
        if changed && total <= goal {
            break;
        }
        let excess = (sizes[at] / 2).max(total.saturating_sub(goal));
        let keep = sizes[at].saturating_sub(excess).max(128);
        let max_bytes = usize::try_from(keep * 4).unwrap_or(usize::MAX).max(400);
        let Some((message, log)) = cut(&messages[at], max_bytes, context) else {
            continue;
        };
        total = total - sizes[at] + text_tokens(message.content());
        short.push((at, message));
        logs.extend(log);
        changed = true;
    }
    write_logs(logs, &context.secrets).await?;
    set_messages(history, short);
    Ok(changed)
}

/// The message with both ends of its text, unless that saves nothing.
fn cut(
    message: &Message,
    max_bytes: usize,
    context: &ToolContext,
) -> Option<(Message, Option<LogFile>)> {
    let text = message.content();
    if utf16::len(text) <= SMALL_CHARS || text.len() <= max_bytes {
        return None;
    }
    let log = known_pointer(text).is_none().then(|| {
        let id = message.as_tool().map_or_else(
            // The place of a message changes, its text does not.
            || format!("overflow-{}", stable_id(text, 16)),
            |result| result.tool_call_id.clone(),
        );
        LogFile::new(&context.log_dir, &id, text)
    });
    let pointer = log
        .as_ref()
        .map(|log| format!("\n\n{}", log.pointer()))
        .unwrap_or_default();
    let room = max_bytes.saturating_sub(pointer.len()).max(240);
    let content = truncate_middle(text, room).text + &pointer;
    if utf16::len(&content) >= utf16::len(text) {
        return None;
    }
    Some((with_text(message, content), log))
}

/// The message with a cut text. References go: the text they name may be what was cut, and the
/// harness would not send it again.
pub(crate) fn with_text(message: &Message, content: String) -> Message {
    match message {
        Message::User(turn) => UserMessage {
            content,
            memory_references: None,
            module_references: None,
            skill_references: None,
            ..(**turn).clone()
        }
        .into(),
        Message::Assistant(turn) => {
            let mut turn = turn.clone();
            turn.content = content;
            turn.into()
        }
        Message::Tool(result) => excerpt(result, content).into(),
    }
}

#[cfg(test)]
mod tests {
    use fl_base::testing::temp_dir;
    use fl_events::memory_command::{MemoryLevel, MemoryReference};
    use fl_events::{ImagePart, ToolMessage};
    use fl_ports::testing::tool_context;

    use super::*;

    fn turn(content: &str) -> UserMessage {
        UserMessage {
            content: content.to_owned(),
            synthetic: true,
            ..UserMessage::default()
        }
    }

    #[tokio::test]
    async fn results_go_first_and_a_huge_message_keeps_both_ends() {
        let folder = temp_dir();
        let mut context = tool_context(&folder);
        context.log_dir = folder.join("logs").into();
        let image = ImagePart {
            media_type: "image/png".to_owned(),
            inline: None,
            path: None,
            data: "AAAA".into(),
            name: None,
            estimated_tokens: None,
        };
        let seen = UserMessage {
            images: Some(vec![image]),
            ..turn("Look.")
        };
        let huge = format!("START {} END", "some words ".repeat(4_000));
        let known = UserMessage {
            memory_references: Some(vec![MemoryReference {
                id: "m1".to_owned(),
                revision: 1,
                level: MemoryLevel::Full,
            }]),
            ..turn(&huge)
        };
        let result = ToolMessage {
            tool_call_id: "c/1".to_owned(),
            name: "bash".to_owned(),
            content: format!("FIRST {} LAST", "log ".repeat(4_000)),
            is_error: Some(true),
            ..ToolMessage::default()
        };
        let history = ChatHistory::new(vec![seen.into(), known.into(), result.clone().into()]);
        assert!(emergency_shrink(&history, 2_000, &context).await.unwrap());

        let messages = history.messages();
        let seen = messages[0].as_user().unwrap();
        assert_eq!(seen.images, None);
        let note = "[1 earlier image(s) offloaded to preserve context; re-read if needed]";
        assert_eq!(seen.content, format!("Look.\n\n{note}"));

        let cut = messages[1].as_user().unwrap();
        assert!(cut.synthetic && cut.content.starts_with("START "));
        assert_eq!(cut.memory_references, None);
        let (text, path) = cut.content.split_once("\n\n[full output: ").unwrap();
        assert!(
            text.ends_with(" END") && text.len() < 8_000,
            "{}",
            text.len()
        );
        let saved = std::fs::read_to_string(path.trim_end_matches(']')).unwrap();
        assert_eq!(saved, huge);

        let error = messages[2].content();
        assert!(error.starts_with("[microcompacted: earlier bash error output trimmed"));
        assert!(error.contains("FIRST ") && error.contains(" LAST\n[full output: "));
        assert_eq!(
            std::fs::read_to_string(folder.join("logs/c_1.log")).unwrap(),
            result.content
        );

        let small = ChatHistory::new(vec![turn("Hi.").into()]);
        assert!(!emergency_shrink(&small, 2_000, &context).await.unwrap());
    }
}
