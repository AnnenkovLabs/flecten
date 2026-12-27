//! The share of the window each new tool result gets.

use std::path::Path;

use fl_base::markdown::markdown_excerpt;
use fl_base::truncate::truncate_middle;
use fl_base::{Result, utf16};
use fl_context::{PROFILE_4, ToolOutputBudgetInput, tool_output_budget, tool_output_class};
use fl_events::{Message, ToolMessage};
use fl_ports::ToolContext;

use crate::history::ChatHistory;
use crate::logs::{LogFile, known_pointer, write_logs};
use crate::microcompact::{excerpt, set_messages, trailing_batch};
use crate::sizes::text_tokens;

/// New results of the last batch: they came after the last time this was measured.
fn new_results(history: &ChatHistory, messages: &[Message]) -> Vec<usize> {
    let batch = trailing_batch(messages);
    let start = batch.start.max(history.budgeted());
    (start..batch.end)
        .filter(|&at| messages[at].as_tool().is_some())
        .collect()
}

/// Cuts results of the last batch that are too large for the room that is left; returns how many.
/// `used` is the whole request with them, `limit` the part of the window it may fill.
pub(crate) async fn budget_tool_outputs(
    history: &ChatHistory,
    used: u64,
    limit: u64,
    reserve: u64,
    context: &ToolContext,
) -> Result<usize> {
    let messages = history.messages();
    let results = new_results(history, &messages);
    let new_tokens = |at: &usize| text_tokens(messages[*at].content());
    let mut used_tokens = used.saturating_sub(results.iter().map(new_tokens).sum());
    let mut changed: Vec<(usize, Message)> = Vec::new();
    let mut logs = Vec::new();
    for (done, &at) in results.iter().enumerate() {
        let Some(result) = messages[at].as_tool() else {
            continue;
        };
        let room = tool_output_budget(
            ToolOutputBudgetInput {
                context_window: limit + reserve,
                reserve_tokens: reserve,
                used_tokens,
                pending_calls: (results.len() - done) as u64,
                profile: PROFILE_4,
            },
            tool_output_class(&result.name),
        );
        let tokens = text_tokens(&result.content);
        if tokens <= room.tokens {
            used_tokens += tokens;
            continue;
        }
        let max = usize::try_from(room.chars).unwrap_or(usize::MAX);
        let (short, log) = fit(result, max, &context.log_dir);
        used_tokens += text_tokens(&short.content);
        changed.push((at, short.into()));
        logs.extend(log);
    }
    write_logs(logs, &context.secrets).await?;
    let trimmed = changed.len();
    if trimmed > 0 {
        // The model saw an excerpt, so what `read` marked as shown is not all in front of it.
        context.reads.clear_shown();
    }
    set_messages(history, changed);
    history.mark_budgeted();
    Ok(trimmed)
}

/// An excerpt of a result within `max` characters, with the place of its full text.
fn fit(result: &ToolMessage, max: usize, log_dir: &Path) -> (ToolMessage, Option<LogFile>) {
    let text = &result.content;
    let log = known_pointer(text)
        .is_none()
        .then(|| LogFile::new(log_dir, &result.tool_call_id, text));
    let suffix = log
        .as_ref()
        .map(|log| format!("\n\n{}", log.pointer()))
        .unwrap_or_default();
    let room = max.saturating_sub(utf16::len(&suffix));
    let title = if result.is_error == Some(true) {
        "Tool error excerpt"
    } else {
        "Tool result excerpt"
    };
    let fields = [("Tool", Some(result.name.clone()))];
    let mut content = markdown_excerpt(title, &fields, text, room);
    if content.is_empty() {
        content = truncate_middle(text, room.max(160)).text;
    }
    (excerpt(result, content + &suffix), log)
}
