//! Which lines of a journal a copy of a chat keeps, and how they are rewritten for its new id.

use std::path::Path;

use fl_base::json::JsonObject;
use fl_base::paths::SessionPaths;
use fl_base::redact::Redactor;
use fl_base::{Error, Result, time};
use fl_events::event::ContextCompacted;
use fl_events::storage::{EventEnvelope, ForkSessionOptions};
use fl_events::{Event, EventKind, RunResult, RunStopReason, Usage};
use serde_json::Value;

use super::branches::{Projector, Step};
use super::envelope::{SCHEMA_VERSION, parse_line};
use super::lines::{each_line, head};

/// An event as far as a copy cares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ForkEvent {
    TurnStarted(u64),
    TurnFinished(u64),
    UserMessage,
    MessageFinished,
    SessionFinished,
    Compacted { page: u64 },
    WorkerStarted,
    WorkerEnded,
    WorkerCompacted { page: u64 },
    Other,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ForkRow {
    /// The line in the journal, counted from 1.
    pub line: u64,
    pub seq: u64,
    pub event: ForkEvent,
}

fn page_of(compacted: &ContextCompacted) -> u64 {
    let summary = compacted
        .context_summary
        .as_ref()
        .map(|summary| summary.page);
    compacted.page.or(summary).unwrap_or(0)
}

impl ForkEvent {
    fn of(event: &Event) -> Self {
        match &event.kind {
            EventKind::TurnStarted { turn } => Self::TurnStarted(*turn),
            EventKind::TurnFinished { turn, .. } => Self::TurnFinished(*turn),
            EventKind::MessageFinished(_) => Self::MessageFinished,
            EventKind::SessionFinished { .. } => Self::SessionFinished,
            EventKind::ContextCompacted(compacted) => Self::Compacted {
                page: page_of(compacted),
            },
            EventKind::WorkerEvent { event } => match &event.kind {
                EventKind::SessionStarted(_) => Self::WorkerStarted,
                EventKind::SessionFinished { .. } | EventKind::RunInterrupted { .. } => {
                    Self::WorkerEnded
                }
                EventKind::ContextCompacted(compacted) => Self::WorkerCompacted {
                    page: page_of(compacted),
                },
                _ => Self::Other,
            },
            _ if super::branches::is_user_message(event) => Self::UserMessage,
            _ => Self::Other,
        }
    }
}

/// The events of the selected branch, read without keeping their content.
pub(crate) fn read_rows(journal: &Path) -> Result<Vec<ForkRow>> {
    let redactor = Redactor::new(&[]);
    let mut projector = Projector::new();
    let mut rows = Vec::new();
    each_line(journal, &mut |line, bytes| {
        let quick = head(bytes).and_then(|head| {
            let event = match (head.kind, head.nested) {
                ("message.finished", _) => ForkEvent::MessageFinished,
                ("session.finished", _) => ForkEvent::SessionFinished,
                ("worker.event", Some("session.started")) => ForkEvent::WorkerStarted,
                ("worker.event", Some("session.finished" | "run.interrupted")) => {
                    ForkEvent::WorkerEnded
                }
                ("worker.event", Some("context.compacted") | None)
                | (
                    "session.started" | "steer.applied" | "turn.started" | "turn.finished"
                    | "context.compacted" | "history.edited" | "history.selected",
                    _,
                ) => return None,
                _ => ForkEvent::Other,
            };
            Some((head.seq, event))
        });
        let (seq, event) = match quick {
            Some((seq, event)) => {
                projector.push(seq, &Step::Other)?;
                (seq, event)
            }
            None => {
                let Ok(envelope) = parse_line(&redactor, bytes, line) else {
                    return Ok(());
                };
                projector.push(envelope.seq, &Step::of(&envelope.event))?;
                (envelope.seq, ForkEvent::of(&envelope.event))
            }
        };
        rows.push(ForkRow { line, seq, event });
        Ok(())
    })?;
    let selected = projector.finish().selected;
    Ok(selected.into_iter().map(|index| rows[index]).collect())
}

/// The last number the copy keeps: an explicit one, the end of a turn or an answer, or everything.
pub(crate) fn cutoff(rows: &[ForkRow], options: &ForkSessionOptions, id: &str) -> Result<u64> {
    if let Some(sequence) = options.sequence {
        return Ok(sequence);
    }
    if let Some(message) = options.message {
        let mut sent = rows
            .iter()
            .filter(|row| row.event == ForkEvent::UserMessage);
        let count = sent.clone().count();
        let message = usize::try_from(message).unwrap_or(usize::MAX);
        if message < 1 || message > count {
            return Err(Error::invalid(format!(
                "session {id} has {count} user messages"
            )));
        }
        return Ok(sent
            .nth(message)
            .map_or(u64::MAX, |next| next.seq.saturating_sub(1)));
    }
    let Some(turn) = options.turn else {
        return Ok(u64::MAX);
    };
    let last = |event: ForkEvent| rows.iter().rev().find(|row| row.event == event);
    if let Some(finished) = last(ForkEvent::TurnFinished(turn)) {
        return Ok(finished.seq);
    }
    let started = last(ForkEvent::TurnStarted(turn))
        .ok_or_else(|| Error::invalid(format!("turn {turn} not found in session {id}")))?;
    let next = rows.iter().find(|row| {
        let later = matches!(row.event, ForkEvent::TurnStarted(other) if other > turn);
        later && row.seq > started.seq
    });
    Ok(next.map_or(u64::MAX, |next| next.seq.saturating_sub(1)))
}

/// The folders of a chat and of its copy.
pub(crate) struct ForkPaths {
    pub source: SessionPaths,
    pub target: SessionPaths,
}

/// One line of the journal for the copy; nothing for a line that is not an event.
pub(crate) fn rewrite_line(
    bytes: &[u8],
    row: &ForkRow,
    paths: &ForkPaths,
    id: &str,
) -> Option<String> {
    let text = String::from_utf8_lossy(bytes);
    let Ok(Value::Object(mut line)) = fl_base::json::parse(&text) else {
        return None;
    };
    let is_enveloped = line.contains_key("event") && line.contains_key("seq");
    let ts = line.shift_remove("ts").filter(|_| is_enveloped);
    let mut event = if is_enveloped {
        line.shift_remove("event")?
    } else {
        Value::Object(line)
    };
    fork_page_references(&mut event, &paths.source, &paths.target);
    let fields = event.as_object_mut()?;
    let is_error = fields.get("type").is_some_and(|name| name == "error");
    if !is_error || fields.contains_key("sessionId") {
        fields.insert("sessionId".to_owned(), id.into());
    }
    let mut envelope = JsonObject::new();
    envelope.insert("seq".to_owned(), row.seq.into());
    envelope.insert(
        "ts".to_owned(),
        ts.unwrap_or_else(|| time::now_iso().into()),
    );
    envelope.insert("schemaVersion".to_owned(), SCHEMA_VERSION.into());
    envelope.insert("sessionId".to_owned(), id.into());
    envelope.insert("event".to_owned(), event);
    Some(fl_base::json::stringify(&Value::Object(envelope)))
}

/// Points a compaction, also one inside the Worker, to the archived pages of the copy.
pub fn fork_page_references(event: &mut Value, source: &SessionPaths, target: &SessionPaths) {
    let Some(fields) = event.as_object_mut() else {
        return;
    };
    let kind = fields.get("type").and_then(Value::as_str);
    let replace = |fields: &mut JsonObject, source: [&Path; 2], target: [&Path; 2]| {
        for key in ["summary", "path"] {
            if let Some(Value::String(text)) = fields.get_mut(key) {
                *text = text.replace(&*source[0].to_string_lossy(), &target[0].to_string_lossy());
                if key == "summary" {
                    *text =
                        text.replace(&*source[1].to_string_lossy(), &target[1].to_string_lossy());
                }
            }
        }
    };
    match kind {
        Some("context.compacted") => {
            replace(
                fields,
                [&source.pages, &source.logs],
                [&target.pages, &target.logs],
            );
        }
        Some("worker.event") => {
            let parent = fields.get("sessionId").and_then(Value::as_str);
            let source_worker = parent.map_or_else(
                || worker_folder(&source.session),
                |parent| source.session.with_file_name(format!("{parent}_worker")),
            );
            let target_worker = worker_folder(&target.session);
            let Some(Value::Object(child)) = fields.get_mut("event") else {
                return;
            };
            if child
                .get("type")
                .is_some_and(|name| name == "context.compacted")
            {
                let folders = |worker: &Path| [worker.join("pages"), worker.join("logs")];
                let (from, to) = (folders(&source_worker), folders(&target_worker));
                replace(child, [&from[0], &from[1]], [&to[0], &to[1]]);
            }
            let id = target_worker
                .file_name()
                .unwrap_or_default()
                .to_string_lossy();
            child.insert("sessionId".to_owned(), id.into());
        }
        _ => {}
    }
}

/// The folder of the Worker of the session in `session`.
pub(crate) fn worker_folder(session: &Path) -> std::path::PathBuf {
    let name = session.file_name().unwrap_or_default().to_string_lossy();
    session.with_file_name(format!("{name}_worker"))
}

/// The lines that close a copy, so that it opens as a past task and not as a crashed one.
pub(crate) fn closing_lines(rows: &[ForkRow], id: &str, source_id: &str) -> Vec<EventEnvelope> {
    let mut events = Vec::new();
    let mut boundaries = rows.iter().rev();
    let last_worker = boundaries
        .find(|row| matches!(row.event, ForkEvent::WorkerStarted | ForkEvent::WorkerEnded));
    if last_worker.is_some_and(|row| row.event == ForkEvent::WorkerStarted) {
        let interrupted = EventKind::RunInterrupted {
            at: time::now_ms(),
            reason: "Worker history copied to a new session.".to_owned(),
        };
        let event = Box::new(Event::new(&format!("{id}_worker"), interrupted));
        events.push(EventKind::WorkerEvent { event });
    }
    let turns = rows.iter().map(|row| match row.event {
        ForkEvent::TurnFinished(turn) => turn,
        _ => 0,
    });
    let result = RunResult {
        session_id: id.to_owned(),
        pass: false,
        stop_reason: RunStopReason::End,
        summary: format!("Forked from {source_id}."),
        turns: turns.max().unwrap_or(0),
        usage: Usage::default(),
        budget: None,
    };
    events.push(EventKind::SessionFinished {
        result: Box::new(result),
    });
    let last_seq = rows.iter().map(|row| row.seq).max().unwrap_or(0);
    let numbered = events.into_iter().zip(last_seq + 1..);
    numbered
        .map(|(kind, seq)| EventEnvelope {
            seq,
            ts: time::now_iso(),
            schema_version: SCHEMA_VERSION,
            session_id: id.to_owned(),
            event: Event::new(id, kind),
        })
        .collect()
}
