//! The structured state that goes on after a compaction, fitted to its budget.

use fl_base::{Error, Result, utf16};
use fl_context::{SummarizeContext, estimate_tokens};
use fl_events::Message;
use fl_events::context_summary::{ContextSummary, PageCheckpoint, SummaryFields};

use super::deterministic::{latest_request, original_request, previous_summary};
use super::render::{PageRender, Pointers, page_context_message};
use super::report::{ReportOp, completed_page_report};
use super::summary::PageField;

const MAX_REQUEST_UNITS: usize = 8_000;

/// The text of a continuation message.
pub fn render_continuation(value: &ContextSummary, pointers: &Pointers) -> String {
    let request = value.original_request.as_deref().map(|request| {
        if utf16::len(request) > MAX_REQUEST_UNITS {
            let head = utf16::head(request, MAX_REQUEST_UNITS);
            format!("{head}\n...[original request truncated at 8,000 chars]")
        } else {
            request.to_owned()
        }
    });
    let mut text = page_context_message(&PageRender {
        page: value.page,
        summary: &value.fields,
        request: request.as_deref(),
        pointers: pointers.clone(),
    });
    if let Some(page) = &value.active_page {
        text += &format!(
            "\n\n## Active logical page\n{}\n\n{}\n\nContinue this page and call context complete before beginning another.",
            page.title, page.objective
        );
    }
    let loaded = value
        .active_mcp_tools
        .as_deref()
        .unwrap_or_default()
        .join(", ");
    if !loaded.is_empty() {
        let note = fl_base::prompt!("loaded-tools.md", trim).replacen("{{names}}", &loaded, 1);
        text += &format!("\n\n{note}");
    }
    text
}

/// Every path that needs no model uses this state, repeated compaction included. `page` defaults
/// to the one after the previous summary.
pub fn continuation_page(
    messages: &[Message],
    context: &SummarizeContext<'_>,
    fields: SummaryFields,
    page: Option<u64>,
    pointers: &Pointers,
) -> Result<ContextSummary> {
    let previous = previous_summary(messages);
    let complete = completed_page_report(messages);
    let has_report = complete.is_some();
    let checkpoint = match complete {
        Some(found) if found.op != ReportOp::Block => {
            Some(PageCheckpoint::new(found.report, found.final_result))
        }
        _ => previous.and_then(|summary| summary.checkpoint.clone()),
    };
    let filled = |text: Option<&str>| text.filter(|text| !text.is_empty()).map(str::to_owned);
    let mut result = ContextSummary {
        page: page.unwrap_or_else(|| previous.map_or(0, |summary| summary.page) + 1),
        fields,
        active_mcp_tools: context
            .loaded_tools
            .clone()
            .or_else(|| previous.and_then(|summary| summary.active_mcp_tools.clone())),
        checkpoint,
        original_request: filled(original_request(messages)),
        latest_request: filled(latest_request(messages)),
        active_page: context.active_page.clone(),
    };
    // shortcut: bounded excerpts keep the latest outcomes; full pages and logs are the way back.
    while estimate_tokens(&render_continuation(&result, pointers), context.profile).tokens
        > context.target_tokens
    {
        let mut field = PageField::Changed;
        for next in PageField::ALL {
            if utf16::len(next.of(&result.fields)) > utf16::len(field.of(&result.fields)) {
                field = next;
            }
        }
        let length = utf16::len(field.of(&result.fields));
        if length <= 32 {
            let Some(request) = &result.original_request else {
                // The target is below the bare template; the smallest summary is returned.
                break;
            };
            let length = utf16::len(request);
            // 131 is the shortest cut with its ellipsis; a longer text can still shrink.
            result.original_request = (length > 131)
                .then(|| format!("{}...", utf16::head(request, (length * 3 / 5).max(128))));
            continue;
        }
        if pointers.path.is_none()
            && has_report
            && matches!(field, PageField::Changed | PageField::Risks)
        {
            return Err(Error::invalid(
                "Checkpoint contents exceed the working set and no durable page reference is available",
            ));
        }
        let size = (length * 3 / 4).max(24);
        let text = field.of_mut(&mut result.fields);
        *text = if field == PageField::Next {
            format!("{}...", utf16::head(text, size))
        } else {
            format!("...{}", utf16::tail(text, size))
        };
    }
    Ok(result)
}
