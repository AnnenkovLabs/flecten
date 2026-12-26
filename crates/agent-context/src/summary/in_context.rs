//! The end of a logical page: the model asks for it with the `context` tool and writes the summary
//! of the page itself.

use std::sync::{Arc, Mutex, PoisonError};

use fl_base::{BoxFuture, Error, Result};
use fl_events::{ToolCall, ToolResult};
use fl_memory::PageRuntime;
use fl_proto::compaction::{CompactionReason, CompactionTrigger};
use serde::Deserialize;

use super::strip::strip_tool_call;
use super::warm::warm_summary;
use crate::compaction::compact_context_if_needed;
use crate::compaction::life::CompactionLife;
use crate::history::ChatHistory;
use crate::options::{CompactionCause, CompactionOptions, CompactionRequest, LoopOptions};
use crate::sizes::context_estimate;

const SUMMARIZE: &str = "context_page_summarize";

#[derive(Deserialize)]
struct Trigger {
    kind: String,
    focus: Option<String>,
}

fn requested<'a>(calls: &'a [ToolCall], results: &[ToolResult]) -> Option<(&'a str, Trigger)> {
    let done = calls.iter().zip(results).filter(|(_, result)| result.ok);
    done.into_iter().find_map(|(call, result)| {
        let trigger = Trigger::deserialize(result.data.as_ref()?).ok()?;
        (trigger.kind == SUMMARIZE).then_some((call.id.as_str(), trigger))
    })
}

/// Ends the page when a result of the batch asks for it. The call that asked leaves the history,
/// the model summarizes the page on its warm cache, and the summary takes its place. Whether it did.
pub fn run_in_context_compaction<'a>(
    history: &'a ChatHistory,
    calls: &'a [ToolCall],
    results: &'a [ToolResult],
    options: &'a LoopOptions,
    pages: &'a PageRuntime,
) -> BoxFuture<'a, Result<bool>> {
    Box::pin(async move {
        let Some((call_id, trigger)) = requested(calls, results) else {
            return Ok(false);
        };
        checkpoint(history, call_id, trigger.focus, &options.base).await?;
        pages.checkpointed();
        Ok(true)
    })
}

async fn checkpoint(
    history: &ChatHistory,
    call_id: &str,
    focus: Option<String>,
    options: &CompactionOptions,
) -> Result<()> {
    let focus = focus.filter(|focus| !focus.is_empty());
    let signal = options.summary_signal();
    let mut request = CompactionRequest {
        cause: Some(CompactionCause::PageCheckpoint),
        focus: focus.clone(),
        ..CompactionRequest::default()
    };
    // The model works for a while before the compaction proper, so the row starts now.
    let life = CompactionLife::new(options.emit.clone());
    life.adopt(Some(&request), CompactionTrigger::Agent);
    let mut visible = history.messages().to_vec();
    life.start(context_estimate(&options.system, &visible, &*options.tools));
    // The summary is made of a copy: a stopped one leaves the history as it was.
    strip_tool_call(&mut visible, call_id);
    let summary = async {
        let focus = match (focus, &options.language) {
            (Some(focus), Some(language)) => Some(language.input(&focus).await?),
            (focus, _) => focus,
        };
        let writer = options.page_writer.as_ref();
        let memory = writer.and_then(|writer| writer.memory_checkpoint());
        warm_summary(
            &visible,
            options,
            &signal,
            focus.as_deref(),
            memory.as_ref(),
        )
        .await
    }
    .await;
    let summary = summary.inspect_err(|error| match signal.is_aborted() {
        true => life.end(CompactionReason::Aborted, None),
        false => life.end(CompactionReason::Error, Some(&error.message)),
    })?;

    strip_tool_call(&mut history.edit(), call_id);
    // Without a summary the page is made mechanically: asking again would cost a cold request.
    let page_writer = options.page_writer.clone().filter(|_| summary.is_some());
    request.id = life.id();
    request.started = true;
    request.fallback = summary.is_none();
    request.precomputed_summary = summary;
    let waiting = Mutex::new(Some(request));
    let options = CompactionOptions {
        page_writer,
        take_request: Some(Arc::new(move || {
            waiting
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take()
        })),
        ..options.clone()
    };
    let result = compact_context_if_needed(history, &options).await?;
    if !result.compacted {
        let reason = result
            .reason
            .map_or("no checkpoint", |reason| reason.as_str());
        return Err(Error::internal(format!(
            "Logical page checkpoint failed: {reason}"
        )));
    }
    Ok(())
}
