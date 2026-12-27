//! The cheap step before a compaction: older tool results become previews and older pictures leave,
//! without asking a model.

use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use fl_base::strings::{is_space, trim};
use fl_base::truncate::truncate_middle;
use fl_base::{Result, utf16};
use fl_events::{Message, ToolMessage, UserMessage};

use crate::history::ChatHistory;
use crate::logs::{LogFile, known_pointer, write_logs};
use crate::sizes::text_tokens;

/// Recent tool results that stay in a proactive step.
pub(crate) const PRUNE_PROTECT_TOKENS: u64 = 36_000;
/// A proactive step frees at least this much, or it would spoil the prompt cache turn after turn.
pub(crate) const PRUNE_MINIMUM_TOKENS: u64 = 20_000;
const KEEP_RECENT_TOOLS: usize = 6;
const KEEP_RECENT_IMAGE_TURNS: usize = 2;
/// Above this many pictures a request is refused by some services, whatever its size. Then the older
/// ones leave at once down to half, so that the prompt cache breaks rarely.
const MAX_PICTURES: usize = 100;
const PREVIEW_CHARS: usize = 320;
const ERROR_PREVIEW_BYTES: usize = 1_600;
const PRUNED_MARKER: &str = "[microcompacted:";
/// Results the model needs whole for as long as they are in the history.
const PROTECTED_TOOLS: [&str; 4] = ["skill", "context", "memory", "todo"];

/// What a step leaves alone.
#[derive(Debug, Clone, Copy)]
pub(crate) struct MicrocompactOptions {
    pub keep_tools: usize,
    /// Turns with pictures that keep them; `None` keeps all pictures.
    pub keep_images: Option<usize>,
    /// The newest results up to this size stay even beyond `keep_tools`.
    pub protect_tokens: u64,
    pub minimum_tokens: u64,
}

impl MicrocompactOptions {
    /// Well before the limit: worth it only when it frees a lot.
    pub fn proactive() -> Self {
        Self {
            keep_tools: KEEP_RECENT_TOOLS,
            keep_images: None,
            protect_tokens: PRUNE_PROTECT_TOKENS,
            minimum_tokens: PRUNE_MINIMUM_TOKENS,
        }
    }

    /// Over the limit: frees what it can.
    pub fn emergency() -> Self {
        Self {
            keep_tools: KEEP_RECENT_TOOLS,
            keep_images: Some(KEEP_RECENT_IMAGE_TURNS),
            protect_tokens: 0,
            minimum_tokens: 0,
        }
    }
}

/// The messages a step would change.
pub(crate) struct MicrocompactPlan {
    tools: Vec<usize>,
    images: Vec<usize>,
    pub reclaimable_tokens: u64,
}

/// What a step did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Microcompacted {
    pub tools: usize,
    pub images: usize,
}

/// Size above which a result is cut, and the size of its preview.
fn sizes(result: &ToolMessage) -> (u64, u64) {
    match result.is_error {
        Some(true) => (1_200, (ERROR_PREVIEW_BYTES as u64 + 160).div_ceil(4)),
        _ => (600, (PREVIEW_CHARS as u64 + 160).div_ceil(4)),
    }
}

fn pictures(message: &Message) -> usize {
    let images = message.as_user().and_then(|user| user.images.as_ref());
    images.map_or(0, Vec::len)
}

pub(crate) fn has_too_many_pictures(messages: &[Message]) -> bool {
    messages.iter().map(pictures).sum::<usize>() > MAX_PICTURES
}

/// Older turns with pictures beyond the newest `MAX_PICTURES / 2`. The newest turn always stays.
fn crowded(messages: &[Message]) -> Vec<usize> {
    if !has_too_many_pictures(messages) {
        return Vec::new();
    }
    let mut kept = 0;
    let turns = messages.iter().enumerate().rev();
    let turns = turns.filter(|(_, message)| pictures(message) > 0);
    let gone = turns.enumerate().filter(|(newer, (_, message))| {
        kept += pictures(message);
        *newer > 0 && kept > MAX_PICTURES / 2
    });
    gone.map(|(_, (at, _))| at).collect()
}

/// Finds what can go. Below `minimum_tokens` that is only pictures a request cannot hold.
pub(crate) fn plan(messages: &[Message], options: &MicrocompactOptions) -> MicrocompactPlan {
    let results = messages
        .iter()
        .enumerate()
        .rev()
        .filter_map(|(at, message)| {
            let result = message.as_tool()?;
            Some((at, result, text_tokens(&result.content)))
        });
    let mut protected = 0;
    let mut tools = Vec::new();
    let mut reclaimable_tokens = 0;
    for (newer, (at, result, tokens)) in results.enumerate() {
        if newer < options.keep_tools || protected < options.protect_tokens {
            protected += tokens;
            continue;
        }
        let (threshold, preview) = sizes(result);
        let kept = PROTECTED_TOOLS.contains(&result.name.as_str())
            || result.content.starts_with(PRUNED_MARKER);
        if !kept && tokens > threshold {
            tools.push(at);
            reclaimable_tokens += tokens.saturating_sub(preview);
        }
    }
    let mut plan = MicrocompactPlan {
        tools,
        images: crowded(messages),
        reclaimable_tokens,
    };
    if reclaimable_tokens < options.minimum_tokens {
        plan.tools.clear();
        return plan;
    }
    if let Some(keep) = options.keep_images {
        let turns = messages.iter().enumerate().rev();
        let turns = turns.filter(|(_, message)| pictures(message) > 0);
        let gone: Vec<usize> = turns.skip(keep).map(|(at, _)| at).collect();
        plan.images.retain(|at| !gone.contains(at));
        plan.images.extend(gone);
    }
    plan
}

/// The preview of a result, and the file for its full text unless one is known.
fn preview(result: &ToolMessage, log_dir: &Path) -> (ToolMessage, Option<LogFile>) {
    let text = &result.content;
    let failed = result.is_error == Some(true);
    let known = known_pointer(text).map(str::to_owned);
    let log = known
        .is_none()
        .then(|| LogFile::new(log_dir, &result.tool_call_id, text));
    let pointer = known.or_else(|| log.as_ref().map(LogFile::pointer));
    let body = if failed {
        truncate_middle(text, ERROR_PREVIEW_BYTES).text
    } else {
        let head = utf16::head(text, PREVIEW_CHARS).trim_end_matches(is_space);
        let cut = utf16::len(text) > PREVIEW_CHARS;
        format!("{head}{}", if cut { "\n..." } else { "" })
    };
    let kind = if failed { " error" } else { "" };
    let content = format!(
        "{PRUNED_MARKER} earlier {}{kind} output trimmed to save context]\n{body}\n{}",
        result.name,
        pointer.unwrap_or_default()
    );
    (excerpt(result, content), log)
}

/// A result with a shorter text. What it said about memory and modules is no longer all there.
pub(crate) fn excerpt(result: &ToolMessage, content: String) -> ToolMessage {
    ToolMessage {
        content,
        memory_references: None,
        module_references: None,
        ..result.clone()
    }
}

fn without_images(turn: &UserMessage, count: usize) -> UserMessage {
    let note =
        format!("[{count} earlier image(s) offloaded to preserve context; re-read if needed]");
    UserMessage {
        content: if trim(&turn.content).is_empty() {
            note
        } else {
            format!("{}\n\n{note}", turn.content)
        },
        images: None,
        ..turn.clone()
    }
}

/// Carries a plan out: full texts go to the log folder first, then the history changes.
pub(crate) async fn apply(
    history: &ChatHistory,
    plan: &MicrocompactPlan,
    log_dir: &Path,
    secrets: &Arc<Vec<String>>,
) -> Result<Microcompacted> {
    let messages = history.messages();
    let mut changed: Vec<(usize, Message)> = Vec::new();
    let mut logs = Vec::new();
    let mut done = Microcompacted::default();
    for &at in &plan.tools {
        if let Some(result) = messages[at].as_tool() {
            let (short, log) = preview(result, log_dir);
            changed.push((at, short.into()));
            logs.extend(log);
            done.tools += 1;
        }
    }
    for &at in &plan.images {
        if let Some(turn) = messages[at].as_user() {
            let count = turn.images.as_ref().map_or(0, Vec::len);
            changed.push((at, without_images(turn, count).into()));
            done.images += count;
        }
    }
    write_logs(logs, secrets).await?;
    set_messages(history, changed);
    Ok(done)
}

/// Puts changed messages in their places.
pub(crate) fn set_messages(history: &ChatHistory, changed: Vec<(usize, Message)>) {
    if changed.is_empty() {
        return;
    }
    let mut messages = history.edit();
    for (at, message) in changed {
        messages[at] = message;
    }
}

/// The results of the last batch: what follows the last answer of the model on the current page.
pub(crate) fn trailing_batch(messages: &[Message]) -> Range<usize> {
    let page = fl_context::page_start_index(messages);
    let answer = messages[page..]
        .iter()
        .rposition(|message| message.as_assistant().is_some());
    answer.map_or(page, |at| page + at + 1)..messages.len()
}

#[cfg(test)]
mod tests {
    use fl_base::testing::temp_dir;
    use fl_events::ImagePart;

    use super::*;

    fn result(id: &str, text: String, failed: bool) -> Message {
        ToolMessage {
            tool_call_id: id.to_owned(),
            name: "read".to_owned(),
            content: text,
            is_error: failed.then_some(true),
            ..ToolMessage::default()
        }
        .into()
    }

    #[test]
    fn a_step_ahead_of_the_limit_waits_until_it_frees_a_lot() {
        for (old, freed) in [(40_000, false), (100_000, true)] {
            let mut messages = vec![result("old", "R".repeat(old), false)];
            messages.extend((0..6).map(|n| result(&n.to_string(), "R".repeat(26_000), false)));
            let plan = plan(&messages, &MicrocompactOptions::proactive());
            assert_eq!(!plan.tools.is_empty(), freed, "{old}");
            assert_eq!(plan.reclaimable_tokens >= PRUNE_MINIMUM_TOKENS, freed);
        }
    }

    #[tokio::test]
    async fn an_error_keeps_both_ends_and_only_the_newest_pictures_stay() {
        let error = format!("HEAD_123\n{}TAIL_999", "stack line\n".repeat(6_000));
        let picture = ImagePart {
            media_type: "image/png".to_owned(),
            inline: None,
            path: None,
            data: "AAAA".into(),
            name: None,
            at_seconds: None,
            estimated_tokens: None,
        };
        let look = |text: &str, count: usize| -> Message {
            UserMessage {
                content: text.to_owned(),
                images: Some(vec![picture.clone(); count]),
                ..UserMessage::default()
            }
            .into()
        };
        let mut messages = vec![
            look("Compare", 2),
            look("", 1),
            look("third", 1),
            look("last", 1),
        ];
        messages.push(result("failed", error, true));
        messages.extend((0..6).map(|n| result(&n.to_string(), "ok".to_owned(), false)));
        let plan = plan(&messages, &MicrocompactOptions::emergency());
        let history = ChatHistory::new(messages);
        let dir = temp_dir();
        let done = apply(&history, &plan, &dir, &Arc::default()).await.unwrap();
        assert_eq!(
            done,
            Microcompacted {
                tools: 1,
                images: 3
            }
        );
        let messages = history.messages();
        let note = |count| {
            format!("[{count} earlier image(s) offloaded to preserve context; re-read if needed]")
        };
        assert_eq!(messages[0].content(), format!("Compare\n\n{}", note(2)));
        assert_eq!(messages[1].content(), note(1));
        let left = |at: usize| {
            messages[at]
                .as_user()
                .unwrap()
                .images
                .as_ref()
                .map(Vec::len)
        };
        assert_eq!(
            [left(0), left(1), left(2), left(3)],
            [None, None, Some(1), Some(1)]
        );
        let text = messages[4].content();
        assert!(
            text.contains("HEAD_123") && text.contains("TAIL_999"),
            "{text}"
        );
        assert!(text.len() < 3_000);
    }

    #[test]
    fn more_pictures_than_a_request_holds_leave_from_the_oldest_turn() {
        let picture = ImagePart {
            media_type: "image/png".to_owned(),
            inline: None,
            path: None,
            data: "AAAA".into(),
            name: None,
            at_seconds: None,
            estimated_tokens: None,
        };
        let look = |count: usize| -> Message {
            UserMessage {
                images: Some(vec![picture.clone(); count]),
                ..UserMessage::default()
            }
            .into()
        };
        let gone = |counts: &[usize]| {
            let messages: Vec<Message> = counts.iter().map(|count| look(*count)).collect();
            plan(&messages, &MicrocompactOptions::proactive()).images
        };
        assert!(gone(&[50, 50]).is_empty());
        assert_eq!(gone(&[60, 1, 30, 20]), [1, 0]);
        // What the person has just sent goes out whatever its size.
        assert!(gone(&[120]).is_empty());
    }
}
