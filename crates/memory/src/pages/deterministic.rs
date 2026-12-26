//! The page built from messages and tool calls alone, when no model summarizes.

use fl_base::strings::trim;
use fl_base::utf16;
use fl_events::context_summary::{ContextSummary, SummaryFields};
use fl_events::{Message, ToolCall};

use super::report::{InlineReport, ReportOp, is_context_tool};

const MUTATING_TOOLS: [&str; 6] = [
    "write",
    "edit",
    "apply_patch",
    "notebook_edit",
    "delete",
    "move",
];
const MAX_LINE_UNITS: usize = 240;
const MAX_BULLETS: usize = 24;

pub(crate) fn clip(text: &str, limit: usize) -> String {
    let clean = trim(text);
    if utf16::len(clean) <= limit {
        clean.to_owned()
    } else {
        format!("{}...", utf16::head(clean, limit))
    }
}

fn one_line(text: &str, limit: usize) -> String {
    clip(&text.replace('\n', " "), limit)
}

fn argument<'a>(call: &'a ToolCall, key: &str) -> Option<&'a str> {
    call.args.get(key)?.as_str().filter(|text| !text.is_empty())
}

fn arg_path(call: &ToolCall) -> Option<&str> {
    let keys = ["path", "file", "file_path", "target", "cwd"];
    keys.iter().find_map(|key| argument(call, key))
}

fn describe(call: &ToolCall) -> String {
    match argument(call, "command") {
        Some(command) => format!("{} `{}`", call.name, one_line(command, 160)),
        None => trim(&format!(
            "{} {}",
            call.name,
            arg_path(call).unwrap_or_default()
        ))
        .to_owned(),
    }
}

/// The previous text of a field and the newest distinct lines.
fn bullets(lines: &[String], empty: &str, previous: Option<&str>) -> String {
    let mut unique: Vec<&String> = Vec::new();
    for line in lines {
        if !unique.contains(&line) {
            unique.push(line);
        }
    }
    let newest = &unique[unique.len().saturating_sub(MAX_BULLETS)..];
    let text = previous
        .filter(|previous| !previous.is_empty())
        .map(str::to_owned)
        .into_iter()
        .chain(newest.iter().map(|line| format!("- {line}")))
        .collect::<Vec<_>>()
        .join("\n");
    if text.is_empty() {
        format!("- {empty}")
    } else {
        text
    }
}

pub(crate) fn previous_summary(messages: &[Message]) -> Option<&ContextSummary> {
    let users = messages.iter().rev().filter_map(Message::as_user);
    let mut summaries = users.filter_map(|turn| turn.context_summary.as_deref());
    summaries.next()
}

pub(crate) fn latest_request(messages: &[Message]) -> Option<&str> {
    let mut users = messages.iter().rev().filter_map(Message::as_user);
    let turn = users.find(|turn| !turn.synthetic)?;
    match &turn.context_summary {
        Some(summary) => summary.latest_request.as_deref(),
        None => Some(&turn.content),
    }
}

/// The first request of the span: the statement of the task survives word for word.
pub fn original_request(messages: &[Message]) -> Option<&str> {
    for turn in messages.iter().filter_map(Message::as_user) {
        if turn.synthetic {
            continue;
        }
        match &turn.context_summary {
            Some(summary) => {
                let request = summary.original_request.as_deref();
                if let Some(request) = request.filter(|text| !text.is_empty()) {
                    return Some(request);
                }
            }
            None => return Some(turn.memory_source.as_deref().unwrap_or(&turn.content)),
        }
    }
    None
}

#[derive(Default)]
struct Scan<'a> {
    changed: Vec<String>,
    paths: Vec<String>,
    rules: Vec<String>,
    risks: Vec<String>,
    pending: Vec<&'a ToolCall>,
    next: Option<String>,
    report: Option<InlineReport>,
}

impl<'a> Scan<'a> {
    fn read(&mut self, message: &'a Message) {
        match message {
            Message::User(turn) => {
                if turn.context_summary.is_none() && !turn.synthetic {
                    self.rules
                        .push(format!("User: {}", one_line(&turn.content, MAX_LINE_UNITS)));
                }
            }
            Message::Assistant(turn) => {
                for call in &turn.tool_calls {
                    let same = |p: &&ToolCall| !call.id.is_empty() && p.id == call.id;
                    match self.pending.iter().position(same) {
                        Some(at) => self.pending[at] = call,
                        None => self.pending.push(call),
                    }
                    self.paths.extend(arg_path(call).map(str::to_owned));
                }
            }
            Message::Tool(result) => {
                let failed = result.is_error == Some(true);
                let output = one_line(&result.content, MAX_LINE_UNITS);
                let at = self
                    .pending
                    .iter()
                    .position(|call| !call.id.is_empty() && call.id == result.tool_call_id);
                let Some(at) = at.filter(|&at| self.pending[at].name == result.name) else {
                    self.risks.push(format!(
                        "{} result has no matching call: {output}",
                        result.name
                    ));
                    return;
                };
                let call = self.pending.remove(at);
                if is_context_tool(&call.name)
                    && !failed
                    && let Some(found) = InlineReport::parse(&call.args)
                {
                    self.checkpoint(found);
                }
                if failed {
                    let what = describe(call);
                    self.risks
                        .push(format!("{what} failed; effects unverified: {output}"));
                } else if MUTATING_TOOLS.contains(&call.name.as_str())
                    || argument(call, "command").is_some()
                {
                    let what = describe(call);
                    self.changed
                        .push(format!("{what} returned successfully: {output}"));
                }
            }
        }
    }

    fn checkpoint(&mut self, found: InlineReport) {
        self.next = Some(found.report.next.clone());
        let evidence = found.report.evidence.iter().cloned();
        if found.op == ReportOp::Block {
            let summary = &found.report.summary;
            self.risks
                .push(format!("Unfinished logical page: {summary}"));
            self.risks.extend(evidence);
        } else {
            self.changed.push(found.report.summary.clone());
            self.changed.extend(evidence);
            self.report = Some(found);
        }
    }
}

fn reported(
    found: InlineReport,
    scan: &Scan<'_>,
    previous: Option<&SummaryFields>,
) -> SummaryFields {
    let report = found.report;
    let mut changed = vec![report.summary];
    changed.extend(report.findings.into_iter().flatten());
    changed.extend(report.result);
    changed.extend(found.final_result);
    changed.push("## Evidence".to_owned());
    changed.extend(report.evidence);
    let none = if report.open_risks.is_some() {
        "No open risks reported in this checkpoint"
    } else {
        "Open risks were not supplied; check the archived evidence before assuming resolution"
    };
    SummaryFields {
        changed: changed.join("\n\n"),
        r#where: bullets(&scan.paths, "Sources are in the page transcript", None),
        rules: bullets(
            &scan.rules,
            "Preserve the original user request",
            previous.map(|p| p.rules.as_str()),
        ),
        next: report.next,
        risks: bullets(&report.open_risks.unwrap_or_default(), none, None),
    }
}

/// The five fields from structured records, with no model call.
pub fn deterministic_page(messages: &[Message]) -> SummaryFields {
    let previous = previous_summary(messages).map(|summary| &summary.fields);
    let mut scan = Scan::default();
    messages.iter().for_each(|message| scan.read(message));
    if let Some(found) = scan.report.take() {
        return reported(found, &scan, previous);
    }
    for call in &scan.pending {
        let what = describe(call);
        scan.risks.push(format!(
            "{what} result unavailable; execution and effects unverified"
        ));
    }
    let request = latest_request(messages)
        .map(|text| clip(text, 2_000))
        .filter(|text| !text.is_empty())
        .map(|text| format!(":\n{text}"))
        .unwrap_or_default();
    let go_on = format!("Continue the user's latest request{request}");
    SummaryFields {
        changed: bullets(
            &scan.changed,
            "no file changes or commands recorded",
            previous.map(|p| p.changed.as_str()),
        ),
        r#where: bullets(
            &scan.paths,
            "no paths recorded",
            previous.map(|p| p.r#where.as_str()),
        ),
        rules: bullets(
            &scan.rules,
            "no explicit rules recorded",
            previous.map(|p| p.rules.as_str()),
        ),
        next: match &scan.next {
            Some(next) => format!("- {next}\n\n{go_on}"),
            None => format!("- {go_on}"),
        },
        risks: bullets(
            &scan.risks,
            "none recorded",
            previous.map(|p| p.risks.as_str()),
        ),
    }
}
