//! What a leading chat can look at: models, chats and one chat.

use fl_base::Result;
use fl_base::markdown::markdown_value;
use fl_config::{
    HarnessConfig, ReasoningMode, connected_models, find_note, model_notes, reasoning_levels,
    reasoning_mode,
};
use fl_events::storage::SessionSummary;
use fl_events::tool::{Provenance, UntrustedSource};
use fl_events::{EventKind, RunStopReason, ToolResult};

use super::links::{ChatLink, ChatState};
use super::report::{changed_files, file_list, questions_text, recent_messages, sandbox_of};
use super::service::{Core, done};

pub(super) const MODEL_LIMIT: usize = 60;
const LIST_LIMIT: usize = 30;

/// A heading with the count and the first entries, and how many more there are.
fn listed(title: &str, entries: &[String], limit: usize) -> ToolResult {
    let mut lines = vec![format!("# {title} ({})", entries.len())];
    lines.extend(entries.iter().take(limit).cloned());
    if entries.len() > limit {
        let more = entries.len() - limit;
        lines.push(format!("And {more} more. Narrow the list with query."));
    }
    ToolResult::ok(lines.join("\n"))
}

/// Whether an address or the name of its note has the text.
pub(super) fn named(address: &str, note: Option<&str>, query: Option<&str>) -> bool {
    let text = format!("{address} {}", note.unwrap_or_default()).to_lowercase();
    query.is_none_or(|query| text.contains(&query.to_lowercase()))
}

fn model_lines(config: &HarnessConfig, query: Option<&str>) -> Vec<String> {
    let notes = model_notes().unwrap_or_default();
    let lines = connected_models(config).into_iter().filter_map(|entry| {
        let definition = Some(&entry.definition);
        let note = find_note(&notes, &entry.model, definition).map(|note| note.name.as_str());
        let address = format!("{}/{}", entry.provider, entry.model);
        if !named(&address, note, query) {
            return None;
        }
        let mut line = format!("- model: {address}");
        if let Some(note) = note {
            line += &format!(", notes: {note}");
        }
        let levels = match reasoning_mode(definition) {
            ReasoningMode::Effort => reasoning_levels(definition),
            _ => Vec::new(),
        };
        if !levels.is_empty() {
            let levels: Vec<&str> = levels.iter().map(|level| level.as_str()).collect();
            line += &format!(", reasoning: {}", levels.join(", "));
        }
        Some(line)
    });
    lines.collect()
}

/// The state of a chat that nobody leads.
fn own_state(summary: &SessionSummary) -> ChatState {
    if summary
        .attention
        .as_ref()
        .is_some_and(|attention| attention.waiting)
    {
        ChatState::Asking
    } else if summary.running == Some(true) {
        ChatState::Working
    } else if summary.interrupted == Some(true) {
        ChatState::Interrupted
    } else {
        match summary.stop_reason {
            Some(RunStopReason::Error) => ChatState::Failed,
            Some(RunStopReason::Stopped) => ChatState::Stopped,
            _ => ChatState::Finished,
        }
    }
}

fn chat_lines(summary: &SessionSummary, link: Option<&ChatLink>) -> String {
    let state = link.map_or_else(|| own_state(summary), |link| link.state);
    let started = summary.started_by.as_ref();
    let model = link
        .and_then(|link| link.model.as_deref())
        .or_else(|| started.map(|started| started.model.as_str()));
    let leader = link
        .map(|link| link.leader.as_str())
        .or_else(|| started.map(|started| started.chat.as_str()));
    let mut lines = vec![
        format!("- id: {}", summary.id),
        format!("  title: {}", markdown_value(&summary.title)),
        format!("  state: {}", state.as_str()),
    ];
    lines.extend(model.map(|model| format!("  model: {model}")));
    lines.extend(leader.map(|leader| format!("  leader: {leader}")));
    lines.push(format!("  last activity: {}", summary.updated_at));
    lines.join("\n")
}

impl Core {
    pub(super) fn models(&self, query: Option<&str>) -> ToolResult {
        listed(
            "Models",
            &model_lines(&(self.deps.config)(), query),
            MODEL_LIMIT,
        )
    }

    pub(super) async fn list(&self, query: Option<String>) -> Result<ToolResult> {
        let found = self.summaries(query).await?;
        let links = self.links.list().await?;
        let entry = |summary: &SessionSummary| {
            chat_lines(summary, links.iter().find(|link| link.chat == summary.id))
        };
        let entries: Vec<String> = found.iter().map(entry).collect();
        Ok(listed("Chats", &entries, LIST_LIMIT))
    }

    pub(super) async fn read(&self, leader: &str, id: &str) -> Result<ToolResult> {
        let (title, link, summary) = self.existing(id).await?;
        let cwd = &self.deps.cwd;
        let events = self.watch.read(id).await?;
        let files = changed_files(cwd, id, &events).await.unwrap_or_default();
        let (questions, approvals) = (self.watch.questions(id), self.watch.approvals(id));
        let state = match &link {
            Some(link) => link.state,
            None if self.deps.pool.busy(id) => ChatState::Working,
            None => summary.as_ref().map_or(ChatState::Finished, own_state),
        };
        let model = link
            .as_ref()
            .and_then(|link| link.model.clone())
            .or_else(|| {
                events
                    .iter()
                    .rev()
                    .find_map(|event| match &event.event.kind {
                        EventKind::SessionStarted(run) => {
                            Some(format!("{}/{}", run.provider, run.model))
                        }
                        _ => None,
                    })
            });
        let mut lines = vec![
            format!("# Chat: {}", markdown_value(&title)),
            String::new(),
            format!("- id: {id}"),
            format!("- state: {}", state.as_str()),
        ];
        lines.extend(model.as_ref().map(|model| format!("- model: {model}")));
        lines.extend(
            link.as_ref()
                .map(|link| format!("- leader: {}", link.leader)),
        );
        lines.extend(sandbox_of(cwd, id).map(|own| format!("- sandbox branch: {}", own.branch)));
        lines.push(format!("- changed files: {}", file_list(&files)));
        if !questions.is_empty() {
            lines.push(format!(
                "\n## Open questions\n{}",
                questions_text(&questions)
            ));
        }
        if !approvals.is_empty() {
            lines.push("\n## Approvals waiting for the user".to_owned());
            lines.extend(approvals.iter().map(|approval| {
                format!("- {}: {}", approval.tool, markdown_value(&approval.target))
            }));
        }
        lines.push(format!(
            "\n## Latest messages\n{}",
            recent_messages(&events)
        ));
        if link.is_some_and(|link| link.leader == leader && !link.state.is_open()) {
            self.links
                .update(id, Box::new(|link| link.delivered = true))
                .await?;
        }
        let provenance = Provenance {
            source: UntrustedSource::File,
            reference: Some(format!("chat {id}")),
        };
        let result = done(lines.join("\n"), id, &title, model.as_deref());
        Ok(ToolResult {
            provenance: Some(provenance),
            ..result
        })
    }
}
