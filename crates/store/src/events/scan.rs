//! Summaries straight from the journals, for chats the index does not know.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use fl_base::redact::Redactor;
use fl_base::{Error, Result, time};
use fl_events::storage::SessionSummary;
use serde::Deserialize;
use serde::de::IgnoredAny;

use super::branches::{Projector, Step};
use super::envelope::parse_line;
use super::facts::{Fact, new_summary};
use super::lines::{each_line, head};
use super::moved::moved_chat;

/// Letters, digits, `_` and `-`, so an id is always one name inside the folder of sessions.
pub fn is_valid_session_id(id: &str) -> bool {
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-');
    !id.is_empty() && id.bytes().all(plain)
}

/// The folders of sessions, in no order.
pub(crate) fn session_ids(sessions: &Path) -> Result<Vec<String>> {
    let fail = |error| Error::file("read", sessions, error);
    let entries = match fs::read_dir(sessions) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(fail(error)),
    };
    let mut ids = Vec::new();
    for entry in entries {
        let entry = entry.map_err(fail)?;
        if let Ok(name) = entry.file_name().into_string()
            && is_valid_session_id(&name)
            && entry.file_type().is_ok_and(|kind| kind.is_dir())
        {
            ids.push(name);
        }
    }
    Ok(ids)
}

/// One event that matters for the list.
struct Row {
    fact: Option<Fact>,
    /// When a run started; absent in the first versions.
    ts: Option<String>,
}

/// The summary of one session, or nothing without a readable start.
pub(crate) fn scan_journal(sessions: &Path, project: &str, id: &str) -> Option<SessionSummary> {
    let folder = sessions.join(id);
    let journal = folder.join("events.jsonl");
    let meta = fs::metadata(&journal).ok()?;
    let modified = time::iso(time::epoch_ms(meta.modified().ok()?));

    let (rows, selected) = read_rows(&journal).ok()?;
    let start = selected.iter().find_map(|index| match &rows[*index] {
        Row {
            fact: Some(Fact::Started(start)),
            ts,
        } => Some((start, ts)),
        _ => None,
    });
    let (start, started_at) = start?;
    let created_at = started_at.clone().unwrap_or_else(|| {
        let created = meta.created().map(time::epoch_ms).ok().filter(|at| *at > 0);
        created.map_or_else(|| modified.clone(), time::iso)
    });
    let mut summary = new_summary(id, project, start, &created_at);
    for fact in selected
        .iter()
        .filter_map(|index| rows[*index].fact.as_ref())
    {
        fact.apply(&mut summary);
    }
    summary.updated_at = modified;
    summary.moved = moved_chat(&folder);
    Some(summary)
}

/// The events that matter and the indexes of those on the selected branch. Everything else is
/// passed over unparsed, so a journal of any length takes little memory.
fn read_rows(journal: &Path) -> Result<(Vec<Row>, Vec<usize>)> {
    let redactor = Redactor::new(&[]);
    let mut projector = Projector::new();
    let mut rows = Vec::new();
    each_line(journal, &mut |number, line| {
        let quick = head(line).and_then(|head| match head.kind {
            "message.finished" => Some(Some(Fact::Message)),
            "session.state" => Some(waiting(line)),
            "session.started" | "session.titled" | "session.finished" | "run.interrupted"
            | "worker.acceptance" | "steer.applied" | "history.edited" | "history.selected" => None,
            _ => Some(None),
        });
        match quick {
            Some(None) => {}
            Some(fact) => {
                projector.push(0, &Step::Other)?;
                rows.push(Row { fact, ts: None });
            }
            None => {
                let Ok(envelope) = parse_line(&redactor, line, number) else {
                    return Ok(());
                };
                projector.push(envelope.seq, &Step::of(&envelope.event))?;
                rows.push(Row {
                    fact: Fact::of(&envelope.event),
                    ts: (envelope.schema_version > 0).then_some(envelope.ts),
                });
            }
        }
        Ok(())
    })?;
    Ok((rows, projector.finish().selected))
}

/// Whether a `session.state` has an open approval or question.
fn waiting(line: &[u8]) -> Option<Fact> {
    #[derive(Deserialize)]
    struct Line {
        event: Event,
    }
    #[derive(Deserialize)]
    struct Event {
        state: State,
    }
    #[derive(Deserialize)]
    struct State {
        #[serde(default)]
        approvals: Vec<IgnoredAny>,
        questions: Option<Vec<IgnoredAny>>,
    }
    let State {
        approvals,
        questions,
    } = fl_base::json::from_slice::<Line>(line).ok()?.event.state;
    let open = !approvals.is_empty() || questions.is_some_and(|open| !open.is_empty());
    Some(Fact::Waiting(open))
}
