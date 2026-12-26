//! Leaving a dead end: the model asks with the `context` tool, and the page starts over with what
//! came of it.

use fl_context::apply_context_rewind;
use fl_events::event::UsageSource;
use fl_events::{EventKind, ToolResult};
use fl_memory::PageRuntime;
use serde::Deserialize;
use serde_json::Value;

use crate::history::ChatHistory;
use crate::options::LoopOptions;
use crate::sizes::context_estimate;

const REWIND: &str = "context_page_rewind";

#[derive(Deserialize)]
struct Rewind {
    kind: String,
    summary: String,
    next: String,
    focus: Option<String>,
}

fn requested(results: &[ToolResult]) -> Option<Rewind> {
    results
        .iter()
        .filter(|result| result.ok)
        .find_map(|result| {
            let data: &Value = result.data.as_ref()?;
            let rewind = Rewind::deserialize(data).ok()?;
            (rewind.kind == REWIND).then_some(rewind)
        })
}

/// Goes back to the start of the page when a result of the batch asks for it. The page stays open
/// and files stay as they are. Whether it did.
pub fn run_in_context_rewind(
    history: &ChatHistory,
    results: &[ToolResult],
    options: &LoopOptions,
    pages: &PageRuntime,
) -> bool {
    let Some(rewind) = requested(results) else {
        return false;
    };
    let had_page = pages.active().is_some();
    let focus = rewind.focus.filter(|focus| !focus.is_empty());
    apply_context_rewind(
        &mut history.edit(),
        &rewind.summary,
        &rewind.next,
        focus.as_deref(),
        Some(had_page),
    );
    let base = &options.base;
    base.tool_context.reads.clear_shown();
    history.reset_prefix();
    (base.emit)(EventKind::ContextRewound {
        summary: rewind.summary,
        next: rewind.next,
        focus,
    });
    (base.emit)(EventKind::ContextUsage {
        used: context_estimate(&base.system, &history.messages(), &*base.tools),
        window: base.limits.window,
        reserve: base.limits.reserve,
        source: UsageSource::Estimate,
    });
    true
}
