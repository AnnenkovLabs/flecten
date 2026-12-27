//! Puts a summary in the place of the messages it covers.

use fl_base::Result;
use fl_base::error::codes;
use fl_context::{last_effort, summarized_memory};
use fl_events::difficulty::restate_difficulty;
use fl_events::event::{CompactionSource, ContextCompacted};
use fl_events::hooks::{CompactHookPayload, CompactHookReason, HookInput, HookName, HookOutcome};
use fl_events::message::WorkingLanguage;
use fl_events::message_time::last_sent_at;
use fl_events::{EventKind, Message, UserMessage};
use fl_proto::compaction::CompactionReason;

use super::frame::Frame;
use super::summarize::Written;
use crate::options::{CompactionRequest, CompactionResult};
use crate::recovery::working_set_recovery;
use crate::shrink::with_text;

/// A finished summary with everything that belongs to it.
pub(super) struct Done<'a> {
    /// Size of the request before.
    pub before: u64,
    /// The history the summary was made of.
    pub messages: &'a [Message],
    pub summary: String,
    /// The end of the history that stays.
    pub kept: Vec<Message>,
    pub pruned: usize,
    /// Tokens for the restored working set.
    pub recovery: u64,
    pub request: Option<&'a CompactionRequest>,
    pub written: Written,
}

async fn run_hook(
    frame: &Frame<'_>,
    event: HookName,
    payload: CompactHookPayload,
) -> Option<HookOutcome> {
    let options = frame.options;
    let input = HookInput {
        session_id: options.tool_context.session_id.to_string(),
        cwd: options.tool_context.cwd.to_string_lossy().into_owned(),
        compact: Some(payload),
        ..HookInput::default()
    };
    let hooks = options.hooks.as_ref()?;
    let outcome = hooks.run(event, input, options.signal.clone()).await;
    for run in &outcome.runs {
        (options.emit)(EventKind::HookFinished {
            hook: Box::new(run.clone()),
        });
    }
    Some(outcome)
}

/// The messages that stay. Where the text was cut to fit, what it said about memory, modules and
/// skills is no longer all there, so it may be delivered again.
fn kept(original: &[Message], kept: Vec<Message>) -> Vec<Message> {
    let start = original.len().saturating_sub(kept.len());
    let pairs = kept.into_iter().zip(&original[start..]);
    let clear = |(message, original): (Message, &Message)| {
        if message.content() == original.content() {
            return message;
        }
        with_text(&message, message.content().to_owned())
    };
    pairs.map(clear).collect()
}

pub(super) async fn commit(frame: &Frame<'_>, done: Done<'_>) -> Result<CompactionResult> {
    let options = frame.options;
    let unchanged = |reason| Ok(frame.unchanged(done.before, Some(reason)));
    let reason = match done.request {
        Some(_) => CompactHookReason::Manual,
        None => CompactHookReason::Auto,
    };
    let payload = |summary: &str, after| CompactHookPayload {
        summary: summary.to_owned(),
        reason,
        tokens_before: Some(done.before),
        tokens_after: after,
    };
    let hook = run_hook(frame, HookName::Compact, payload(&done.summary, None)).await;
    if let Some(hook) = hook.filter(|hook| hook.blocked) {
        if done.before > frame.limit {
            let denied = || "Compaction denied by hook".to_owned();
            return Err(fl_base::Error::new(
                codes::CONTEXT_OVERFLOW,
                hook.reason.unwrap_or_else(denied),
            ));
        }
        return unchanged(CompactionReason::HookDenied);
    }
    if options.signal.is_aborted() {
        return unchanged(CompactionReason::Aborted);
    }
    let recovery = working_set_recovery(options, done.messages, done.recovery, frame.limit).await;
    if options.signal.is_aborted() {
        return unchanged(CompactionReason::Aborted);
    }
    let mode = restate_difficulty(done.messages, options.role);
    let mut summary = done.summary + &recovery;
    if let Some((_, note)) = &mode {
        summary += "\n\n";
        summary += note;
    }
    let page = done.written.page;
    let context_summary = page
        .as_ref()
        .map(|page| page.context_summary.clone())
        .or(done.written.summary);
    let difficulty = mode.map(|(difficulty, _)| difficulty);
    let sent_at = last_sent_at(done.messages);
    let effort = last_effort(done.messages);
    let kept = kept(done.messages, done.kept);
    let kept_count = kept.len() as u64;
    let language = options.language.as_ref();
    let mut messages: Vec<Message> = vec![
        UserMessage {
            content: summary.clone(),
            effort,
            context_summary: context_summary.clone().map(Box::new),
            difficulty,
            sent_at,
            memory_references: summarized_memory(done.messages),
            working_language: language.map(|_| WorkingLanguage::English),
            source_language: language.map(|language| language.language()),
            ..UserMessage::default()
        }
        .into(),
    ];
    messages.extend(kept);
    options.tool_context.reads.clear_shown();
    frame.history.compacted(messages);
    let after = frame.measure_again()?;
    run_hook(frame, HookName::PostCompact, payload(&summary, Some(after))).await;

    // A person reads the page itself, not the file pointers and instructions meant for the model.
    let shown = page.as_ref().map_or(&summary, |page| &page.markdown);
    let display = match language {
        // The history is compacted already, so a failed translation must not hide that.
        Some(language) => language
            .display(shown)
            .await
            .unwrap_or_else(|_| shown.clone()),
        None => shown.clone(),
    };
    let requested = done.request.is_some_and(|request| request.fallback);
    let focus = done.request.and_then(|request| request.focus.clone());
    (options.emit)(EventKind::ContextCompacted(Box::new(ContextCompacted {
        id: frame.life.id(),
        trigger: Some(frame.life.trigger()),
        fallback: (requested || done.written.fallback).then_some(true),
        display_summary: (display != summary).then_some(display),
        summary,
        context_summary,
        sent_at,
        difficulty,
        effort,
        pruned: done.pruned as u64,
        before: Some(done.before),
        after: Some(after),
        kept: Some(kept_count),
        page: page.as_ref().map(|page| page.page),
        source: Some(
            page.as_ref()
                .map_or(CompactionSource::Deterministic, |page| page.source),
        ),
        path: page
            .and_then(|page| page.path)
            .map(|path| path.to_string_lossy().into_owned()),
        focus: focus.filter(|focus| !focus.is_empty()),
    })));
    frame.life.completed();
    Ok(frame.compacted(after))
}
