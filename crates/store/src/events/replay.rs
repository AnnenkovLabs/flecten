//! Rebuilds the history a model saw from the events of its session.

use std::collections::HashSet;

use fl_context::{
    append_stamp, apply_context_rewind, last_effort, summarized_memory, tool_message,
};
use fl_events::event::{ContextCompacted, MessageFinished, RunRole, SessionStarted, SteerApplied};
use fl_events::message::WorkingLanguage;
use fl_events::message_time::with_time;
use fl_events::storage::EventEnvelope;
use fl_events::{
    AssistantMessage, Event, EventKind, Message, ToolCall, ToolResult, Usage, UserMessage,
};
use fl_proto::actor::is_human;

const LOST_RESULT: &str = "The run was interrupted before this tool result was saved. Whether the operation completed is unknown. Inspect the current state before retrying a mutation.";

/// An event with its number in the journal.
#[derive(Debug, Clone, PartialEq)]
pub struct ReplayEvent {
    pub seq: u64,
    pub event: Event,
}

impl From<EventEnvelope> for ReplayEvent {
    fn from(envelope: EventEnvelope) -> Self {
        Self {
            seq: envelope.seq,
            event: envelope.event,
        }
    }
}

/// Numbers missing from the journal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReplayGap {
    pub after_seq: u64,
    pub before_seq: u64,
}

/// The history and what was odd about its journal.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ReplayResult {
    pub messages: Vec<Message>,
    pub gaps: Vec<ReplayGap>,
    /// Numbers that came again; the first event with a number counts.
    pub duplicate_seqs: Vec<u64>,
    pub usage: Usage,
}

/// Replays the events of one branch in order.
pub fn replay_messages(events: Vec<ReplayEvent>) -> ReplayResult {
    let mut replay = Replay {
        result: ReplayResult::default(),
        has_usage: false,
        pending: None,
        eligible_source: true,
        translated_from: None,
    };
    let mut seen = HashSet::with_capacity(events.len());
    let mut last = 0;
    for ReplayEvent { seq, event } in events {
        if !seen.insert(seq) {
            replay.result.duplicate_seqs.push(seq);
            continue;
        }
        if seq > last + 1 {
            replay.result.gaps.push(ReplayGap {
                after_seq: last,
                before_seq: seq,
            });
        }
        last = last.max(seq);
        replay.apply(event.kind);
    }
    replay.flush_tools();
    replay.result
}

/// The calls of an assistant message that wait for their results.
struct PendingTools {
    /// Where the message is.
    message: usize,
    results: Vec<(ToolCall, ToolResult)>,
}

struct Replay {
    result: ReplayResult,
    has_usage: bool,
    pending: Option<PendingTools>,
    /// The run was started by the user, so its messages can be quoted as memory evidence.
    eligible_source: bool,
    /// Set while the chat works in English for a user who writes in another language.
    translated_from: Option<String>,
}

impl Replay {
    fn apply(&mut self, event: EventKind) {
        match event {
            EventKind::SessionStarted(started) => self.started(*started),
            EventKind::InputTranslated {
                input, language, ..
            } => {
                let users = self.result.messages.iter_mut().rev();
                let last = users.into_iter().find_map(|message| match message {
                    Message::User(user) => Some(user),
                    _ => None,
                });
                if let Some(user) = last {
                    user.content = input;
                    user.working_language = Some(WorkingLanguage::English);
                    user.source_language = Some(language.clone());
                }
                self.translated_from = Some(language);
            }
            EventKind::MessageFinished(message) => self.answered(*message),
            EventKind::ToolFinished { call, result } => self.tool_finished(call, *result),
            EventKind::SteerApplied(steer) => self.steered(*steer),
            EventKind::ClockApplied { text } => {
                self.flush_tools();
                append_stamp(&mut self.result.messages, &text);
            }
            EventKind::MemoryContext(memory) => self.push_user(UserMessage {
                content: memory.text,
                synthetic: true,
                memory_references: Some(memory.references),
                ..UserMessage::default()
            }),
            EventKind::NoticeApplied(notice) => self.push_user(UserMessage {
                content: notice.text,
                synthetic: true,
                module_references: notice.module_references,
                skill_references: notice.skill_references,
                media_of: notice.media_of,
                attachment_refs: notice.attachments.filter(|files| !files.is_empty()),
                ..UserMessage::default()
            }),
            EventKind::ContextCompacted(compacted) => self.compacted(*compacted),
            EventKind::ContextRewound {
                summary,
                next,
                focus,
            } => {
                self.flush_tools();
                let messages = &mut self.result.messages;
                apply_context_rewind(messages, &summary, &next, focus.as_deref(), None);
            }
            EventKind::Usage { usage, .. } => {
                self.result.usage = self.result.usage.add(&usage);
                self.has_usage = true;
            }
            EventKind::TurnFinished { .. } => self.flush_tools(),
            EventKind::SessionFinished { result } => {
                self.flush_tools();
                if !self.has_usage {
                    self.result.usage = result.usage;
                }
            }
            _ => {}
        }
    }

    fn push_user(&mut self, message: UserMessage) {
        self.flush_tools();
        self.result.messages.push(message.into());
    }

    fn started(&mut self, event: SessionStarted) {
        let internal = event.internal == Some(true);
        let continuation = event.continuation == Some(true);
        self.translated_from = None;
        self.eligible_source =
            event.role != Some(RunRole::Worker) && !internal && is_human(event.actor);
        let text = event.input.as_deref().unwrap_or(&event.prompt);
        self.push_user(UserMessage {
            content: with_time(text, event.time.as_ref().map(|time| time.note.as_str())),
            synthetic: continuation || internal,
            sent_at: event.time.as_ref().map(|time| time.sent_at),
            difficulty: event.difficulty,
            effort: event.effort,
            memory_source: (self.eligible_source && !continuation).then_some(event.prompt),
            recordings: event
                .attachment_snapshot
                .and_then(|snapshot| snapshot.recordings),
            attachment_refs: event.attachments.filter(|files| !files.is_empty()),
            ..UserMessage::default()
        });
    }

    fn steered(&mut self, event: SteerApplied) {
        let text = event.input.as_deref().unwrap_or(&event.text);
        let eligible = self.eligible_source && is_human(event.actor);
        self.push_user(UserMessage {
            working_language: self.working_language(),
            source_language: self.source_language(),
            content: with_time(text, event.time.as_ref().map(|time| time.note.as_str())),
            sent_at: event.time.as_ref().map(|time| time.sent_at),
            effort: event.effort,
            memory_source: eligible.then_some(event.text),
            recordings: event
                .attachment_snapshot
                .and_then(|snapshot| snapshot.recordings),
            attachment_refs: event.attachments.filter(|files| !files.is_empty()),
            ..UserMessage::default()
        });
    }

    fn answered(&mut self, event: MessageFinished) {
        self.flush_tools();
        let messages = &mut self.result.messages;
        self.pending = (!event.tool_calls.is_empty()).then(|| PendingTools {
            message: messages.len(),
            results: Vec::new(),
        });
        let message = AssistantMessage {
            working_language: self
                .translated_from
                .as_ref()
                .map(|_| WorkingLanguage::English),
            content: with_summary(event.text, event.summary.as_deref()),
            reasoning: event.reasoning,
            tool_calls: event.tool_calls,
            provider_data: event.provider_data,
        };
        messages.push(message.into());
    }

    fn tool_finished(&mut self, call: ToolCall, result: ToolResult) {
        let Some(pending) = &mut self.pending else {
            let message = tool_message(&call, &result);
            self.result.messages.push(Message::Tool(message));
            return;
        };
        match pending
            .results
            .iter_mut()
            .find(|(known, _)| known.id == call.id)
        {
            Some(known) => *known = (call, result),
            None => pending.results.push((call, result)),
        }
    }

    /// Every call gets exactly one result, in the order of the calls.
    fn flush_tools(&mut self) {
        let Some(PendingTools { message, results }) = self.pending.take() else {
            return;
        };
        let messages = &mut self.result.messages;
        let calls = messages.get(message).and_then(Message::as_assistant);
        let calls = calls.map_or(&[][..], |message| message.tool_calls.as_slice());
        let answered = calls.iter().map(|call| {
            let saved = results.iter().find(|(known, _)| known.id == call.id);
            match saved {
                Some((_, result)) => tool_message(call, result),
                None => tool_message(
                    call,
                    &ToolResult {
                        error: Some(LOST_RESULT.to_owned()),
                        ..ToolResult::default()
                    },
                ),
            }
        });
        let extra = results
            .iter()
            .filter(|(known, _)| !calls.iter().any(|call| call.id == known.id))
            .map(|(call, result)| tool_message(call, result));
        let answers: Vec<Message> = answered.chain(extra).map(Message::Tool).collect();
        messages.extend(answers);
    }

    /// The summary replaces everything except the kept tail, and the tail never starts with a
    /// result whose call went into the summary.
    fn compacted(&mut self, event: ContextCompacted) {
        self.flush_tools();
        let messages = &mut self.result.messages;
        if let Some(kept) = event.kept {
            let kept = usize::try_from(kept).unwrap_or(usize::MAX);
            let tail = messages.len().saturating_sub(kept);
            let results = messages[tail..]
                .iter()
                .take_while(|message| message.as_tool().is_some());
            let start = tail + results.count();
            let summary = UserMessage {
                content: event.summary,
                effort: last_effort(messages),
                context_summary: event.context_summary.map(Box::new),
                sent_at: event.sent_at,
                difficulty: event.difficulty,
                memory_references: summarized_memory(messages),
                ..UserMessage::default()
            };
            messages.splice(..start, [summary.into()]);
        }
        let (language, source) = (self.working_language(), self.source_language());
        if let (Some(_), Some(Message::User(first))) = (language, self.result.messages.first_mut())
        {
            first.working_language = language;
            first.source_language = source;
        }
    }

    fn working_language(&self) -> Option<WorkingLanguage> {
        self.translated_from
            .as_ref()
            .map(|_| WorkingLanguage::English)
    }

    fn source_language(&self) -> Option<String> {
        self.translated_from
            .clone()
            .filter(|language| !language.is_empty())
    }
}

fn with_summary(text: String, summary: Option<&str>) -> String {
    let Some(summary) = summary.filter(|summary| !summary.is_empty()) else {
        return text;
    };
    let said = fl_base::strings::trim(&text);
    if said.is_empty() || said == fl_base::strings::trim(summary) {
        format!("<summary>{summary}</summary>")
    } else {
        format!("{text}\n\n<summary>{summary}</summary>")
    }
}
