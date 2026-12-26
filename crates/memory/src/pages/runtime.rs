//! The lifecycle of the logical page. Successful `context` calls are its durable record, and a
//! summary carries a page that a compaction interrupted.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use fl_base::BoxFuture;
use fl_context::{PageState, page_state};
use fl_events::page_command::{ActivePage, PageCommand, PageReport};
use fl_events::{Message, ToolCall, ToolResult};
use fl_ports::{ContextPages, PageAccess, PageArchive};
use serde_json::{Value, json};

use super::report::{InlineReport, ReportOp};
use crate::History;

/// The pages of one running conversation.
pub struct PageRuntime {
    messages: History,
    archive: Option<Arc<dyn PageArchive>>,
    read_only_tools: Vec<String>,
    checkpointed: AtomicBool,
}

fn refused(error: impl Into<String>) -> ToolResult {
    ToolResult {
        ok: false,
        error: Some(error.into()),
        ..ToolResult::default()
    }
}

fn answer(output: String, data: Value) -> ToolResult {
    let mut result = ToolResult::ok(output);
    result.data = Some(data);
    result
}

fn put(data: &mut Value, key: &str, value: Option<impl Into<Value>>) {
    if let (Value::Object(fields), Some(value)) = (data, value) {
        fields.insert(key.to_owned(), value.into());
    }
}

fn has_summary(messages: &[Message]) -> bool {
    let mut users = messages.iter().filter_map(Message::as_user);
    users.any(|turn| turn.context_summary.is_some())
}

impl PageRuntime {
    pub fn new(
        messages: History,
        archive: Option<Arc<dyn PageArchive>>,
        read_only_tools: Vec<String>,
    ) -> Self {
        Self {
            messages,
            archive,
            read_only_tools,
            checkpointed: AtomicBool::new(false),
        }
    }

    fn state(&self) -> PageState {
        let messages = (self.messages)();
        let inspecting = self.checkpointed.load(Ordering::Relaxed) || has_summary(&messages);
        page_state(&messages, &|name| {
            inspecting && self.read_only_tools.iter().any(|tool| tool == name)
        })
    }

    pub fn active(&self) -> Option<ActivePage> {
        self.state().active
    }

    pub fn pending(&self) -> bool {
        self.state().pending
    }

    /// To be read before compaction replaces the pending call with its continuation.
    pub fn blocked(&self) -> Option<PageReport> {
        self.state().blocked
    }

    pub fn final_result(&self) -> Option<String> {
        self.state().final_result
    }

    /// Evidence reads stay available after a durable checkpoint, restored histories included.
    pub fn can_inspect(&self) -> bool {
        self.checkpointed.load(Ordering::Relaxed) || has_summary(&(self.messages)())
    }

    /// The loop records a successful checkpoint made during this run.
    pub fn checkpointed(&self) {
        self.checkpointed.store(true, Ordering::Relaxed);
    }

    pub fn can_finish(&self) -> bool {
        let state = self.state();
        !state.pending && state.blocked.is_none()
    }

    fn check(&self, calls: &[ToolCall]) -> Option<String> {
        let (mut begins, mut closes) = (false, false);
        for call in calls.iter().filter(|call| call.name == "context") {
            match PageCommand::parse(call.args.clone()) {
                Err(issue) => return Some(format!("Invalid context operation. {issue}")),
                Ok(PageCommand::Begin(_)) => begins = true,
                Ok(
                    PageCommand::Compact { .. }
                    | PageCommand::Complete { .. }
                    | PageCommand::Block(_)
                    | PageCommand::Rewind { .. },
                ) => closes = true,
                Ok(_) => {}
            }
        }
        if begins && closes {
            return Some("Do not combine context begin with context compact, block, or rewind in the same turn.".to_owned());
        }
        let beside =
            |call: &ToolCall| matches!(call.name.as_str(), "context" | "criterion" | "done");
        if closes && !calls.iter().all(beside) {
            return Some("Call context compact alone (or with criterion report), after inspecting all previous tool results.".to_owned());
        }
        self.pending().then(|| {
            "The completed page must be compacted before any further tool call.".to_owned()
        })
    }

    async fn run(&self, args: Value, access: PageAccess) -> ToolResult {
        let command = match PageCommand::parse(args) {
            Ok(command) => command,
            Err(issue) => return refused(issue.to_string()),
        };
        let archive = || self.archive.as_ref().ok_or("Page archive is unavailable.");
        match command {
            PageCommand::List => match archive() {
                Ok(archive) => archive.list(Some(access)).await,
                Err(error) => refused(error),
            },
            PageCommand::Read(input) => match archive() {
                Ok(archive) => archive.read(input, Some(access)).await,
                Err(error) => refused(error),
            },
            PageCommand::Search(input) => match archive() {
                Ok(archive) => archive.search(input, Some(access)).await,
                Err(error) => refused(error),
            },
            command => self.change(command),
        }
    }

    fn change(&self, command: PageCommand) -> ToolResult {
        let state = self.state();
        if state.pending {
            return refused("Wait for the completed page to be compacted.");
        }
        match command {
            PageCommand::Begin(page) => {
                if state.active.is_some() {
                    return refused("Complete the active page before beginning another.");
                }
                let output = format!(
                    "# Active logical page\n\nTitle: {}\n\nObjective: {}",
                    page.title, page.objective
                );
                let data = json!({
                    "kind": "context_page",
                    "op": "begin",
                    "title": page.title,
                    "objective": page.objective,
                });
                answer(output, data)
            }
            PageCommand::Rewind {
                summary,
                next,
                focus,
            } => {
                let output = format!("[Context Rewound]\nSummary: {summary}\nNext: {next}");
                let mut data =
                    json!({ "kind": "context_page_rewind", "summary": summary, "next": next });
                put(&mut data, "focus", focus);
                answer(output, data)
            }
            PageCommand::Compact {
                focus,
                title,
                report: None,
                ..
            } => {
                let mut data = json!({ "kind": "context_page_summarize" });
                put(&mut data, "focus", focus);
                put(&mut data, "title", title);
                let output =
                    "Compaction requested. Removing tool call and injecting summary instructions.";
                answer(output.to_owned(), data)
            }
            command => match InlineReport::of(command) {
                Some(found) => reported(found, state.active),
                None => refused("Invalid context operation."),
            },
        }
    }
}

fn reported(found: InlineReport, active: Option<ActivePage>) -> ToolResult {
    let title = found
        .title
        .clone()
        .or_else(|| active.map(|page| page.title))
        .unwrap_or_else(|| "Completed logical block".to_owned());
    let blocked = found.op == ReportOp::Block;
    let report = found.report;
    let heading = if blocked {
        "# Logical page blocked"
    } else {
        "# Logical page compacted"
    };
    let mut output = vec![heading.to_owned(), report.summary.clone()];
    if let Some(findings) = report.findings.as_ref().filter(|list| !list.is_empty()) {
        output.push("## Findings".to_owned());
        output.extend(findings.iter().cloned());
    }
    if let Some(result) = &report.result {
        output.extend(["## Result".to_owned(), result.clone()]);
    }
    if let Some(result) = &found.final_result {
        output.extend(["## Final result".to_owned(), result.clone()]);
    }
    output.push("## Evidence".to_owned());
    output.extend(report.evidence.iter().map(|item| format!("- {item}")));
    output.extend(["## Next step".to_owned(), report.next.clone()]);
    output.push(
        if blocked {
            "The harness must archive and compact this unfinished page before reporting the blocker."
        } else {
            "The harness must archive and compact this page before continuing."
        }
        .to_owned(),
    );
    let mut data = json!({
        "kind": "context_page",
        "title": title,
        "op": found.op.as_str(),
        "summary": report.summary,
        "evidence": report.evidence,
        "next": report.next,
    });
    put(&mut data, "findings", report.findings);
    put(&mut data, "openRisks", report.open_risks);
    put(&mut data, "result", report.result);
    put(&mut data, "focus", found.focus);
    put(&mut data, "finalResult", found.final_result);
    answer(output.join("\n\n"), data)
}

impl ContextPages for PageRuntime {
    fn execute(&self, args: Value, access: PageAccess) -> BoxFuture<'_, ToolResult> {
        Box::pin(self.run(args, access))
    }

    fn guard(&self, calls: &[ToolCall]) -> Option<String> {
        self.check(calls)
    }
}
