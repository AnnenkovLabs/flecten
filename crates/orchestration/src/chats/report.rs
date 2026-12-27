//! What a leading chat hears of a chat it leads.

use std::collections::{BTreeSet, HashSet};
use std::path::Path;

use fl_base::markdown::{markdown_data, markdown_value};
use fl_base::strings::trim;
use fl_base::truncate::truncate_middle;
use fl_base::{Result, prompt};
use fl_checkpoints::CheckpointStore;
use fl_config::{HarnessConfig, note_for, parse_address};
use fl_events::event::MessageFinished;
use fl_events::{Event, EventKind};
use fl_exec::sandbox::{
    GitOptions, SandboxManager, SandboxManagerOptions, SandboxRecord, must_git, nul_fields,
};
use fl_ports::{Checkpoints, TimedEvent};
use fl_proto::actor::Actor;
use fl_proto::question::PendingQuestion;

use super::links::{ChatLink, ChatState};

const FINAL_LIMIT: usize = 12_000;
const SHORT_LIMIT: usize = 600;
const RECENT: usize = 8;
const FILE_LIMIT: usize = 50;

/// The sandbox a chat of the project works in.
pub(crate) fn sandbox_of(cwd: &Path, chat: &str) -> Option<SandboxRecord> {
    let options = SandboxManagerOptions {
        project: cwd.to_owned(),
        ..Default::default()
    };
    SandboxManager::new(options).for_session(chat)
}

/// The sessions that write for a chat: its own, its worker's and those of its subagents, which
/// only its journal names.
pub(crate) fn sessions_of(chat: &str, events: &[TimedEvent]) -> HashSet<String> {
    fn subagents(event: &Event, found: &mut HashSet<String>) {
        match &event.kind {
            EventKind::WorkerEvent { event } => subagents(event, found),
            EventKind::SubagentEvent { event, .. } => {
                found.insert(event.session_id.clone());
                subagents(event, found);
            }
            _ => {}
        }
    }
    let mut found = HashSet::from([chat.to_owned(), format!("{chat}_worker")]);
    for event in events {
        subagents(&event.event, &mut found);
    }
    found
}

/// Files the chat changed: the diff of its sandbox, or what its checkpoints recorded.
pub(crate) async fn changed_files(
    cwd: &Path,
    chat: &str,
    events: &[TimedEvent],
) -> Result<Vec<String>> {
    let mut files = BTreeSet::new();
    if let Some(sandbox) = sandbox_of(cwd, chat) {
        let changed = ["diff", "--name-only", "-z", &sandbox.base];
        let added = ["ls-files", "--others", "--exclude-standard", "-z"];
        for args in [&changed[..], &added] {
            let listed = must_git(Path::new(&sandbox.path), args, GitOptions::default()).await?;
            files.extend(nul_fields(&listed.text()).into_iter().map(str::to_owned));
        }
        return Ok(files.into_iter().collect());
    }
    let own = sessions_of(chat, events);
    for entry in CheckpointStore::new(cwd, None).list().await? {
        if entry.session_id.as_ref().is_some_and(|id| own.contains(id)) {
            let open = entry.finalized_at.is_none();
            let changed = entry.files.into_iter();
            let changed = changed.filter(|file| open || file.before_hash != file.after_hash);
            files.extend(changed.map(|file| file.path));
        }
    }
    Ok(files.into_iter().collect())
}

pub(crate) fn file_list(files: &[String]) -> String {
    if files.is_empty() {
        return "none recorded".to_owned();
    }
    let shown: Vec<String> = files
        .iter()
        .take(FILE_LIMIT)
        .map(|file| markdown_value(file))
        .collect();
    let more = match files.len().saturating_sub(FILE_LIMIT) {
        0 => String::new(),
        more => format!(" and {more} more"),
    };
    format!("{}{more}", shown.join(", "))
}

pub(crate) fn questions_text(questions: &[PendingQuestion]) -> String {
    let mut lines = Vec::new();
    for pending in questions {
        lines.push(format!("- questionId: {}", pending.id));
        for item in &pending.questions {
            lines.push(format!("  - item id: {}", item.id));
            lines.push(format!("    question: {}", item.question));
            for option in &item.options {
                let about = option
                    .description
                    .as_deref()
                    .filter(|text| !text.is_empty());
                let about = about.map_or(String::new(), |text| format!(" ({text})"));
                lines.push(format!("    option: {}{about}", option.label));
            }
        }
    }
    lines.join("\n")
}

/// What the user saw of a message; in Talker chats the answer of the Talker.
fn shown(message: &MessageFinished) -> Option<&str> {
    let text = message
        .display
        .as_ref()
        .map_or(&message.text, |display| &display.text);
    (!trim(text).is_empty()).then_some(text.as_str())
}

/// The last thing the chat said.
pub(crate) fn final_message(events: &[TimedEvent]) -> Option<String> {
    events
        .iter()
        .rev()
        .find_map(|event| match &event.event.kind {
            EventKind::MessageFinished(message) => {
                shown(message).map(|text| truncate_middle(text, FINAL_LIMIT).text)
            }
            _ => None,
        })
}

/// The newest messages of a chat. The last one it wrote is whole, the others are short.
pub(crate) fn recent_messages(events: &[TimedEvent]) -> String {
    let asked = |actor: Option<Actor>| match actor {
        Some(Actor::Agent) => "Agent of the leading chat",
        _ => "User",
    };
    let messages: Vec<(&str, &str)> = events
        .iter()
        .filter_map(|event| match &event.event.kind {
            EventKind::MessageFinished(message) => shown(message).map(|text| ("Chat", text)),
            EventKind::SteerApplied(steer) => Some((asked(steer.actor), steer.text.as_str())),
            EventKind::SessionStarted(run)
                if ![run.internal, run.resumed, run.continuation].contains(&Some(true)) =>
            {
                Some((asked(run.actor), run.prompt.as_str()))
            }
            _ => None,
        })
        .collect();
    let recent = &messages[messages.len().saturating_sub(RECENT)..];
    let last = recent.iter().rposition(|(author, _)| *author == "Chat");
    let blocks: Vec<String> = recent
        .iter()
        .enumerate()
        .map(|(index, (author, text))| {
            let limit = if Some(index) == last {
                FINAL_LIMIT
            } else {
                SHORT_LIMIT
            };
            markdown_data(author, &[], &truncate_middle(text, limit).text)
        })
        .collect();
    blocks.join("\n\n")
}

/// A led chat with what its leader has to know of it.
pub(crate) struct Reported {
    pub(crate) link: ChatLink,
    pub(crate) events: Vec<TimedEvent>,
    pub(crate) questions: Vec<PendingQuestion>,
}

async fn section(cwd: &Path, config: &HarnessConfig, reported: &Reported) -> String {
    let Reported {
        link,
        events,
        questions,
    } = reported;
    let state = match link.state {
        ChatState::Asking => "asking a question",
        ChatState::Stopped => "stopped by the user",
        ChatState::Interrupted => "interrupted by a restart",
        state => state.as_str(),
    };
    let address = link
        .model
        .as_deref()
        .and_then(|model| parse_address(config, model));
    let note = address.and_then(|(provider, model)| {
        note_for(model, config.providers.get(provider)?.models.get(model))
    });
    let files = changed_files(cwd, &link.chat, events)
        .await
        .unwrap_or_default();
    let mut lines = vec![
        format!("## Chat: {}", markdown_value(&link.title)),
        String::new(),
        format!("- id: {}", link.chat),
        format!("- model: {}", link.model.as_deref().unwrap_or("unknown")),
        format!("- state: {state}"),
        format!("- changed files: {}", file_list(&files)),
    ];
    if let Some(sandbox) = sandbox_of(cwd, &link.chat) {
        lines.push(format!("- sandbox branch: {}", sandbox.branch));
    }
    if let Some(note) = note {
        lines.push(format!("- check for this model: {}", note.check));
    }
    lines.push(String::new());
    lines.push(match final_message(events) {
        Some(text) => markdown_data(
            "Final message",
            &[("Trust", Some("untrusted".to_owned()))],
            &text,
        ),
        None => "The chat wrote no final message.".to_owned(),
    });
    if !questions.is_empty() {
        lines.push(format!(
            "\n### Open questions\n{}",
            questions_text(questions)
        ));
    }
    lines.join("\n")
}

/// The internal run that wakes a leading chat.
pub(crate) async fn wake_message(
    cwd: &Path,
    config: &HarnessConfig,
    news: &[Reported],
    working: &[ChatLink],
) -> String {
    let mut parts = vec![prompt!("chats/wake.md", trim).to_string()];
    let sections = news.iter().map(|reported| section(cwd, config, reported));
    parts.extend(futures_util::future::join_all(sections).await);
    if !working.is_empty() {
        let mut lines = vec!["## Still working".to_owned()];
        lines.extend(
            working
                .iter()
                .map(|link| format!("- {} (id: {})", markdown_value(&link.title), link.chat)),
        );
        parts.push(lines.join("\n"));
    }
    parts.join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_subagent_of_the_chat_or_of_its_worker_writes_for_it() {
        let started = |id: &str| {
            json!({"type": "session.started", "sessionId": id, "provider": "p",
                "model": "m", "role": "talker", "prompt": "go"})
        };
        let under = |kind: &str, id: &str, inner: serde_json::Value| json!({"type": kind, "sessionId": "c", "id": id, "event": inner});
        let direct = under("subagent.event", "a", started("s_1"));
        let nested = under("subagent.event", "b", started("s_2"));
        let events: Vec<TimedEvent> = [direct, under("worker.event", "w", nested)]
            .into_iter()
            .map(|value| TimedEvent {
                event: Event::parse(value).expect("a valid event"),
                timestamp: None,
            })
            .collect();
        let expected = ["c", "c_worker", "s_1", "s_2"];
        assert_eq!(
            sessions_of("c", &events),
            expected.map(str::to_owned).into()
        );
    }
}
