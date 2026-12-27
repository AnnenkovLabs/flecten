//! What the chats that work beside a chat are doing.

use std::collections::BTreeSet;
use std::path::Path;

use fl_base::markdown::markdown_value;
use fl_base::redact::redact;
use fl_base::time::{now_ms, parse_iso};
use fl_base::{Abort, Result, prompt, utf16};
use fl_checkpoints::CheckpointStore;
use fl_events::context_reference::{ContextKind, ContextReference};
use fl_events::storage::SessionSummary;
use fl_events::tool::{Provenance, UntrustedSource};
use fl_events::{EventKind, ToolResult, is_user_message};
use fl_exec::sandbox::SandboxRecord;
use fl_ports::{Checkpoints, TimedEvent};
use futures_util::future::join_all;

use super::service::{Core, stopped};
use super::{HOUR, first_line};
use crate::chats::{changed_files, file_list, sandbox_of, sessions_of};

const NOTE_SOURCE: &str = "flecten:alongside";

/// Files the chat changed since `since`; a sandbox only knows its whole diff.
async fn recent_files(
    cwd: &Path,
    chat: &str,
    events: &[TimedEvent],
    since: i64,
) -> Result<Vec<String>> {
    if sandbox_of(cwd, chat).is_some() {
        return changed_files(cwd, chat, events).await;
    }
    let sessions = sessions_of(chat, events);
    let mut files = BTreeSet::new();
    for entry in CheckpointStore::new(cwd, None).list().await? {
        let own = entry.session_id.is_some_and(|id| sessions.contains(&id));
        if !own || parse_iso(&entry.created_at).is_none_or(|at| at < since) {
            continue;
        }
        let open = entry.finalized_at.is_none();
        let changed = entry
            .files
            .into_iter()
            .filter(|file| open || file.before_hash != file.after_hash);
        files.extend(changed.map(|file| file.path));
    }
    Ok(files.into_iter().collect())
}

fn latest_request(events: &[TimedEvent], chat: &SessionSummary) -> String {
    let event = events
        .iter()
        .rev()
        .find(|event| is_user_message(&event.event));
    first_line(match event.map(|event| &event.event.kind) {
        Some(EventKind::SessionStarted(run)) => &run.prompt,
        Some(EventKind::SteerApplied(steer)) => &steer.text,
        _ => &chat.last_prompt,
    })
}

fn latest_step(events: &[TimedEvent]) -> Option<String> {
    let call = events.iter().rev().find_map(|event| {
        let kind = match &event.event.kind {
            EventKind::WorkerEvent { event } => &event.kind,
            kind => kind,
        };
        match kind {
            EventKind::ToolStarted { call } => Some(call),
            _ => None,
        }
    })?;
    let mut named = ["path", "command", "title"]
        .iter()
        .filter_map(|name| call.args.get(*name)?.as_str());
    let target = named.next().filter(|target| !target.is_empty());
    let target = target.map(|target| format!(" {}", first_line(target)));
    Some(format!("{}{}", call.name, target.unwrap_or_default()))
}

struct Colleague {
    events: Vec<TimedEvent>,
    files: Vec<String>,
    sandbox: Option<SandboxRecord>,
    request: String,
}

impl Core {
    async fn describe(&self, chat: &SessionSummary) -> Result<Colleague> {
        let cwd = &self.deps.cwd;
        let events = self.deps.logs.read(&chat.id).await?;
        let files = recent_files(cwd, &chat.id, &events, now_ms() - HOUR).await;
        Ok(Colleague {
            files: files.unwrap_or_default(),
            sandbox: sandbox_of(cwd, &chat.id),
            request: latest_request(&events, chat),
            events,
        })
    }

    fn state(&self, chat: &SessionSummary) -> String {
        let activity = self.deps.pool.activity().into_iter();
        let peek = activity
            .filter(|entry| entry.session_id == chat.id)
            .map(|entry| entry.peek)
            .next();
        let asks = peek.is_some_and(|peek| {
            let questions = peek.state.and_then(|state| state.questions);
            peek.approvals > 0 || questions.is_some_and(|questions| !questions.is_empty())
        });
        let working = self.working(chat);
        if asks
            || (!working
                && chat
                    .attention
                    .as_ref()
                    .is_some_and(|attention| attention.waiting))
        {
            return "waiting for the user".to_owned();
        }
        if working {
            return "working".to_owned();
        }
        let by_user = if stopped(chat) {
            ", stopped by the user"
        } else {
            ""
        };
        format!("idle since {}{by_user}", chat.updated_at)
    }

    pub(super) async fn list(&self, own: &str, signal: &Abort) -> Result<ToolResult> {
        let found = self.colleagues(Some(own)).await?;
        if found.is_empty() {
            let none = "No other chat of this project was active in the last hour.";
            return Ok(ToolResult::ok(none.to_owned()));
        }
        let journal = self.deps.logs.read(own).await?;
        let own_files = changed_files(&self.deps.cwd, own, &journal)
            .await
            .unwrap_or_default();
        let mut sections = vec![format!("# Chats working alongside ({})", found.len())];
        for chat in &found {
            signal.check()?;
            let Colleague {
                events,
                files,
                sandbox,
                request,
            } = self.describe(chat).await?;
            let shared: Vec<String> = files
                .iter()
                .filter(|file| own_files.contains(file))
                .cloned()
                .collect();
            let mut lines = vec![
                format!("## {}", markdown_value(&redact(&chat.title))),
                format!("- chatId: {}", chat.id),
                format!("- state: {}", self.state(chat)),
                format!("- latest request: {request}"),
            ];
            lines.extend(latest_step(&events).map(|step| format!("- latest step: {step}")));
            lines.push(format!(
                "- files changed in the last hour: {}",
                file_list(&files)
            ));
            lines.extend(sandbox.map(|sandbox| {
                format!("- worktree: {} on branch {}", sandbox.path, sandbox.branch)
            }));
            if !shared.is_empty() {
                lines.push(format!(
                    "- files this chat changed too: {}",
                    file_list(&shared)
                ));
            }
            sections.push(lines.join("\n"));
        }
        let reference = Some("other chats".to_owned());
        let provenance = Some(Provenance {
            source: UntrustedSource::File,
            reference,
        });
        Ok(ToolResult {
            provenance,
            ..ToolResult::ok(sections.join("\n\n"))
        })
    }

    /// The note on the chats that work now; nothing when the chat has it already.
    pub(super) async fn note(&self, own: Option<&str>) -> Result<Option<ContextReference>> {
        let mut found = self.colleagues(own).await?;
        found.retain(|chat| self.working(chat));
        if found.is_empty() {
            return Ok(None);
        }
        // Only what changes the picture: no step or time, so an unchanged note stays equal.
        let about = join_all(found.iter().map(|chat| async move {
            let Colleague {
                files,
                sandbox,
                request,
                ..
            } = self.describe(chat).await?;
            let title = markdown_value(&redact(&chat.title));
            let mut lines = vec![
                format!("- {title} (chatId: {})", chat.id),
                format!("  - working on: {request}"),
                format!("  - files changed: {}", file_list(&files)),
            ];
            lines.extend(sandbox.map(|sandbox| format!("  - worktree: {}", sandbox.path)));
            Ok(lines.join("\n"))
        }));
        let mut sections = about.await.into_iter().collect::<Result<Vec<String>>>()?;
        sections.sort_unstable();
        sections.insert(0, prompt!("chats/peer-note.md", trim).to_string());
        let text = sections.join("\n");
        if let Some(own) = own {
            let events = self.deps.logs.read(own).await?;
            let last = events.iter().rev().find_map(|event| {
                let contexts = match &event.event.kind {
                    EventKind::SessionStarted(run) => run.contexts.as_ref(),
                    EventKind::SteerApplied(steer) => steer.contexts.as_ref(),
                    _ => None,
                };
                contexts?
                    .iter()
                    .rev()
                    .find(|context| context.source == NOTE_SOURCE)
            });
            if last.is_some_and(|last| last.text == text) {
                return Ok(None);
            }
        }
        let titles: Vec<_> = found.iter().map(|chat| redact(&chat.title)).collect();
        Ok(Some(ContextReference {
            kind: ContextKind::Task,
            source: NOTE_SOURCE.to_owned(),
            label: utf16::head(&titles.join(", "), 512).to_owned(),
            text,
        }))
    }
}
