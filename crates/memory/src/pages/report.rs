//! The report a model hands in with a successful `context` call.

use std::collections::HashMap;

use fl_events::Message;
use fl_events::page_command::{PageCommand, PageReport};
use serde_json::Value;

/// Which operation brought a report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportOp {
    Compact,
    Complete,
    Block,
}

impl ReportOp {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Complete => "complete",
            Self::Block => "block",
        }
    }
}

/// A command that carries its report, so that no model has to write a summary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineReport {
    pub op: ReportOp,
    pub title: Option<String>,
    pub focus: Option<String>,
    pub report: PageReport,
    pub final_result: Option<String>,
}

impl InlineReport {
    pub(crate) fn of(command: PageCommand) -> Option<Self> {
        let (op, title, focus, report, final_result) = match command {
            PageCommand::Compact {
                focus,
                title,
                report,
                final_result,
            } => (ReportOp::Compact, title, focus, report?, final_result),
            PageCommand::Complete {
                title,
                report,
                final_result,
            } => (ReportOp::Complete, title, None, report, final_result),
            PageCommand::Block(report) => (ReportOp::Block, None, None, report, None),
            _ => return None,
        };
        Some(Self {
            op,
            title,
            focus,
            report,
            final_result,
        })
    }

    pub(crate) fn parse(args: &Value) -> Option<Self> {
        Self::of(PageCommand::parse(args.clone()).ok()?)
    }
}

pub(crate) fn is_context_tool(name: &str) -> bool {
    name == "context" || name == "compact"
}

/// The last report whose call succeeded: only that is an authoritative checkpoint.
pub fn completed_page_report(messages: &[Message]) -> Option<InlineReport> {
    let mut calls: HashMap<&str, &Value> = HashMap::new();
    let mut report = None;
    for message in messages {
        match message {
            Message::Assistant(turn) => {
                for call in &turn.tool_calls {
                    if !call.id.is_empty() && is_context_tool(&call.name) {
                        calls.insert(&call.id, &call.args);
                    }
                }
            }
            Message::Tool(result) if is_context_tool(&result.name) => {
                let args = calls.remove(result.tool_call_id.as_str());
                if result.is_error != Some(true)
                    && let Some(found) = args.and_then(InlineReport::parse)
                {
                    report = Some(found);
                }
            }
            _ => {}
        }
    }
    report
}
