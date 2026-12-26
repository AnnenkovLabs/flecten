//! What the Worker got done since the Talker last heard of it, without raw logs.

use fl_base::strings::is_space;
use fl_base::utf16;
use fl_context::wrap_untrusted;
use fl_events::tool::{Provenance, UntrustedSource};
use fl_events::{EventKind, ToolCall, ToolResult};
use serde_json::Value;

const RECENT: usize = 8;
const CHECKPOINTS: usize = 3;
const TARGET_LIMIT: usize = 96;
const DETAIL_LIMIT: usize = 140;
const ERROR_LIMIT: usize = 240;
const NOTE_LIMIT: usize = 280;
const PAGE_LIMIT: usize = 1400;
const UPDATE_LIMIT: usize = 4000;

/// Milestones between two updates.
#[derive(Debug, Default)]
pub(crate) struct Progress {
    actions: Vec<String>,
    failures: Vec<String>,
    checkpoints: Vec<String>,
    subagents: Vec<String>,
    errors: Vec<String>,
    /// The last words of the Worker.
    note: String,
    completed: usize,
    failed: usize,
    pending: bool,
}

/// `text` of the Worker as data that carries no authority.
pub(crate) fn from_worker(text: &str, worker_id: &str) -> String {
    let provenance = Provenance {
        source: UntrustedSource::Mcp,
        reference: Some(worker_id.to_owned()),
    };
    wrap_untrusted(text, &provenance)
}

/// `text` on one line, cut to `limit`.
fn compact(text: &str, limit: usize) -> String {
    let words = text.split(is_space).filter(|word| !word.is_empty());
    let line = words.collect::<Vec<_>>().join(" ");
    if utf16::len(&line) <= limit {
        return line;
    }
    format!("{}...", utf16::head(&line, limit - 3))
}

/// What a call works on.
fn target(args: &Value) -> Option<String> {
    let keys = [
        "path", "file", "command", "pattern", "query", "url", "role", "name",
    ];
    let texts = keys.iter().filter_map(|key| args.get(key)?.as_str());
    texts
        .map(|text| compact(text, TARGET_LIMIT))
        .find(|text| !text.is_empty())
}

fn push(list: &mut Vec<String>, line: String, limit: usize) {
    if list.len() == limit {
        list.remove(0);
    }
    list.push(line);
}

impl Progress {
    pub fn has_pending(&self) -> bool {
        self.pending
    }

    /// Takes in an event and tells whether the Talker may want to hear of it.
    pub fn observe(&mut self, event: &EventKind) -> bool {
        match event {
            EventKind::ToolFinished { call, result } => return self.tool(call, result),
            EventKind::ContextCompacted(compacted) => {
                let Some(page) = compacted.page else {
                    return false;
                };
                let summary = compact(&compacted.summary, PAGE_LIMIT);
                let line = format!("Page {page}: {summary}");
                push(&mut self.checkpoints, line, CHECKPOINTS);
            }
            EventKind::SubagentStarted { subagent } => {
                let name = match subagent.name.as_str() {
                    "" => &subagent.agent,
                    name => name,
                };
                let line = format!("- Subagent started: {name} ({})", subagent.id);
                push(&mut self.subagents, line, RECENT);
            }
            EventKind::SubagentFinished { id, result, .. } => {
                let said = match result.summary.as_str() {
                    "" => result.error.as_deref().unwrap_or_default(),
                    summary => summary,
                };
                let status = if result.ok { "finished" } else { "failed" };
                let mut line = format!("- Subagent {status}: {id}");
                let said = compact(said, DETAIL_LIMIT);
                if !said.is_empty() {
                    line.push_str(&format!(" ({said})"));
                }
                push(&mut self.subagents, line, RECENT);
            }
            EventKind::MessageFinished(message) => {
                let note = compact(&message.text, NOTE_LIMIT);
                if !note.is_empty() {
                    self.note = note;
                }
                return false;
            }
            EventKind::Error(error) => {
                let line = format!("- {}", compact(&error.message, ERROR_LIMIT));
                push(&mut self.errors, line, RECENT);
            }
            // The Worker goes on, so what waited for the answer may be told now.
            EventKind::ApprovalResolved { .. } => return self.pending,
            _ => return false,
        }
        self.pending = true;
        true
    }

    fn tool(&mut self, call: &ToolCall, result: &ToolResult) -> bool {
        if matches!(
            call.name.as_str(),
            "worker" | "ask_talker" | "criterion" | "context"
        ) {
            return false;
        }
        self.completed += 1;
        let label = match target(&call.args) {
            Some(target) => format!("{} ({target})", call.name),
            None => call.name.clone(),
        };
        if result.ok {
            let line = format!("- {label} [ok, {}]", call.id);
            push(&mut self.actions, line, RECENT);
        } else {
            self.failed += 1;
            let detail = compact(
                result.error.as_deref().unwrap_or(&result.output),
                DETAIL_LIMIT,
            );
            let mut line = format!("- {label} [failed, {}]", call.id);
            if !detail.is_empty() {
                line.push_str(&format!(": {detail}"));
            }
            push(&mut self.failures, line, RECENT);
        }
        self.pending = true;
        true
    }

    /// The update for the Talker; what it tells is not told again.
    pub fn take(&mut self, worker_id: &str) -> Option<String> {
        if !self.pending {
            return None;
        }
        let seen = std::mem::take(self);
        let failed = match seen.failed {
            0 => String::new(),
            failed => format!(" ({failed} failed)"),
        };
        let mut sections = vec![format!(
            "Worker progress update (still running). Completed calls since last update: {}{failed}.",
            seen.completed
        )];
        let lists = [
            ("Completed milestones", &seen.checkpoints),
            ("Recent actions", &seen.actions),
            ("Failures encountered", &seen.failures),
            ("Subagents", &seen.subagents),
            ("Errors", &seen.errors),
        ];
        for (title, lines) in lists {
            if !lines.is_empty() {
                sections.push(format!("{title}:\n{}", lines.join("\n")));
            }
        }
        if !seen.note.is_empty() {
            sections.push(format!("Latest internal note: {}", seen.note));
        }
        let text = sections.join("\n\n");
        Some(from_worker(utf16::head(&text, UPDATE_LIMIT), worker_id))
    }
}
