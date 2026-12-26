//! The `log` operation of `task`: the whole record of one subagent in a file, with anchors.

use fl_base::redact::Redactor;
use fl_base::{Result, utf16};
use fl_events::event::EventKind;
use fl_events::{Event, ToolResult};
use fl_ports::ToolContext;
use fl_proto::subagents::{SubagentInfo, SubagentUpdate};
use fl_text::markdown_data;
use serde_json::Value;

use crate::util::{self, fail};

struct Anchor {
    line: usize,
    title: String,
    preview: String,
    failure: bool,
}

struct Log {
    redactor: Redactor,
    lines: Vec<String>,
    anchors: Vec<Anchor>,
}

impl Log {
    fn append(&mut self, title: &str, mut body: Value, focus: Option<&str>, failure: bool) {
        self.redactor.value(&mut body);
        let heading = self.redactor.text(title).into_owned();
        if let Some(focus) = focus {
            let focus = self.redactor.text(focus);
            let head = utf16::head(&focus, 120);
            self.anchors.push(Anchor {
                line: self.lines.len() + 1,
                title: heading.clone(),
                preview: head.split('\n').next().unwrap_or_default().to_owned(),
                failure,
            });
        }
        self.lines.push(format!("## {heading}"));
        let body = fl_base::json::stringify_pretty(&body);
        self.lines.extend(body.split('\n').map(str::to_owned));
    }

    /// An event of the session of the subagent.
    fn child(&mut self, event: &Event) -> Result<()> {
        let mut body = serde_json::to_value(event)?;
        match &event.kind {
            EventKind::ToolFinished { call, result } => {
                let state = if result.ok { "Result" } else { "Failed" };
                let title = format!("{state} \u{b7} {}", call.name);
                if let Some(Value::Object(result)) = body.get_mut("result") {
                    result.shift_remove("output");
                }
                let focus = result.error.as_deref().unwrap_or(&result.output);
                self.append(&title, body, Some(focus), !result.ok);
                let output = self.redactor.text(&result.output).into_owned();
                self.lines.extend(output.split('\n').map(str::to_owned));
            }
            kind => {
                let title = match kind {
                    EventKind::ToolStarted { call } => format!("Call {}", call.name),
                    EventKind::MessageFinished(_) => "Assistant".to_owned(),
                    EventKind::Error(_) => "Error".to_owned(),
                    EventKind::SubagentUpdate { .. } => body
                        .pointer("/update/kind")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    other => other.name().to_owned(),
                };
                let focus = match kind {
                    EventKind::Error(error) => Some(error.message.clone()),
                    EventKind::MessageFinished(message) => {
                        Some(message.text.clone()).filter(|text| !text.is_empty())
                    }
                    EventKind::SubagentUpdate {
                        update: SubagentUpdate::Message { message },
                    } => Some(message.text.clone()),
                    _ => None,
                };
                let failure = matches!(kind, EventKind::Error(_));
                self.append(&title, body, focus.as_deref(), failure);
            }
        }
        Ok(())
    }
}

/// Rebuilds from the branch of the chat. The caller never supplies a file system path.
pub(crate) async fn task_log(
    info: &SubagentInfo,
    args: &Value,
    context: &ToolContext,
) -> Result<ToolResult> {
    let Some(journal) = &context.subagent_journal else {
        return Ok(fail("Session journal unavailable."));
    };
    let events = fl_base::abortable(journal(), &context.signal).await?;
    let mut log = Log {
        redactor: Redactor::new(&context.secrets),
        lines: Vec::new(),
        anchors: Vec::new(),
    };
    for raw in &events {
        context.signal.check()?;
        let event = match &raw.kind {
            EventKind::WorkerEvent { event } => event,
            _ => raw,
        };
        match &event.kind {
            EventKind::SubagentStarted { subagent } if subagent.id == info.id => {
                let body = serde_json::to_value(subagent)?;
                log.append("Assignment", body, Some(&subagent.prompt), false);
            }
            EventKind::SubagentFinished { id, result, .. } if *id == info.id => {
                let body = serde_json::to_value(result)?;
                let focus = result.error.as_deref().unwrap_or(&result.summary);
                log.append("Report", body, Some(focus), false);
            }
            EventKind::SubagentEvent { id, event } if *id == info.id => log.child(event)?,
            _ => {}
        }
    }
    let Log { lines, anchors, .. } = log;
    if lines.is_empty() {
        return Ok(fail("No recorded events for this agent."));
    }
    let key = fl_base::hash::sha256_hex(info.id.as_bytes());
    let path = context.log_dir.join(format!("subagent-{key}.md"));
    let data = format!("{}\n", lines.join("\n")).into_bytes();
    fl_base::fs::write_atomic(&path, data, Some(0o600), &context.signal).await?;

    let offset = util::int(args, "offset");
    let limit = util::int(args, "limit");
    let body: Vec<String> = if offset.is_some() || limit.is_some() {
        let offset = offset.unwrap_or(1).max(1) as usize;
        lines
            .iter()
            .skip(offset - 1)
            .take(limit.unwrap_or(20) as usize)
            .enumerate()
            .map(|(index, line)| format!("{}  {line}", offset + index))
            .collect()
    } else {
        // The first anchor, the last three failures and the last five.
        let failures: Vec<usize> = (0..anchors.len())
            .filter(|at| anchors[*at].failure)
            .collect();
        let mut picked: Vec<usize> = (0..anchors.len().min(1))
            .chain(
                failures
                    .iter()
                    .copied()
                    .skip(failures.len().saturating_sub(3)),
            )
            .chain(anchors.len().saturating_sub(5)..anchors.len())
            .collect();
        picked.sort_unstable();
        picked.dedup();
        picked
            .iter()
            .map(|at| &anchors[*at])
            .map(|a| format!("Line {} \u{b7} {} \u{b7} {}", a.line, a.title, a.preview))
            .collect()
    };
    let path = path.to_string_lossy().into_owned();
    let output = markdown_data(
        "Subagent log",
        &[
            ("Agent", Some(info.name.clone())),
            ("File", Some(path.clone())),
            ("Lines", Some(lines.len().to_string())),
            ("Trust", Some("untrusted".to_owned())),
        ],
        &body.join("\n"),
    );
    Ok(ToolResult {
        full_output_path: Some(path),
        ..ToolResult::ok(output)
    })
}
