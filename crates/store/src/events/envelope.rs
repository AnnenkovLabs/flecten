//! Reading journal lines. A damaged line is reported and never hides the lines around it.

use std::path::{Path, PathBuf};

use fl_base::json::{self, JsonObject};
use fl_base::redact::Redactor;
use fl_base::{BoxFuture, Result, task, time};
use fl_events::event::EVENT_TYPES;
use fl_events::storage::EventEnvelope;
use fl_events::{Event, EventKind};
use serde::Deserialize;
use serde_json::Value;

use super::lines::{each_line, head};

/// The version of the lines this program writes.
pub const SCHEMA_VERSION: u32 = 1;

/// A line that gave no event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CorruptLine {
    /// Counted from 1.
    pub line: u64,
    pub error: String,
    /// The line is an event of a known type and only its fields cannot be read.
    pub payload_only: bool,
}

/// Everything a journal holds. An event of a newer version is kept as `EventKind::Unknown`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TolerantRead {
    pub envelopes: Vec<EventEnvelope>,
    pub corrupt: Vec<CorruptLine>,
}

/// Reads a whole journal with credentials masked. A missing one is empty.
pub fn read_tolerant(path: &Path) -> BoxFuture<'static, Result<TolerantRead>> {
    let path = path.to_owned();
    task::blocking("journal read", Box::new(move || read_journal(&path)))
}

/// Reads only the events of these types and leaves the others unparsed.
pub fn read_events(
    path: PathBuf,
    types: &'static [&'static str],
) -> BoxFuture<'static, Result<Vec<EventEnvelope>>> {
    task::blocking(
        "journal search",
        Box::new(move || {
            let mut found = Vec::new();
            let wants = |kind: &str, _: &[u8]| types.contains(&kind);
            pick_events(&path, &wants, &mut |envelope| found.push(envelope))?;
            Ok(found)
        }),
    )
}

pub(crate) fn read_journal(path: &Path) -> Result<TolerantRead> {
    let redactor = Redactor::new(&[]);
    let mut read = TolerantRead::default();
    each_line(path, &mut |number, line| {
        match parse_line(&redactor, line, number) {
            Ok(envelope) => read.envelopes.push(envelope),
            Err(corrupt) => read.corrupt.push(corrupt),
        }
        Ok(())
    })?;
    Ok(read)
}

/// Calls `visit` for the events that `wants` picks by their type and raw line.
pub(crate) fn pick_events(
    path: &Path,
    wants: &dyn Fn(&str, &[u8]) -> bool,
    visit: &mut dyn FnMut(EventEnvelope),
) -> Result<()> {
    let redactor = Redactor::new(&[]);
    each_line(path, &mut |number, line| {
        if head(line).is_some_and(|head| !wants(head.kind, line)) {
            return Ok(());
        }
        if let Ok(envelope) = parse_line(&redactor, line, number)
            && wants(envelope.event.name(), line)
        {
            visit(envelope);
        }
        Ok(())
    })
}

/// The envelope without its event.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Frame {
    seq: u64,
    ts: String,
    schema_version: u32,
    session_id: String,
}

/// Reads one line and masks the credentials in it.
pub(crate) fn parse_line(
    redactor: &Redactor,
    line: &[u8],
    number: u64,
) -> Result<EventEnvelope, CorruptLine> {
    let text = String::from_utf8_lossy(line);
    let text = redactor.string(&text);
    let parsed = match json::parse_as::<EventEnvelope>(&text) {
        Ok(envelope) => frame_fault(&envelope.ts, envelope.schema_version, &envelope.session_id)
            .map_or(Ok(envelope), |fault| Err((fault, false))),
        Err(error) => match json::parse(&text) {
            Ok(Value::Object(fields)) => parse_fields(fields, number),
            Ok(_) => Err(("event line must be an object".to_owned(), false)),
            Err(_) => Err((error.message, false)),
        },
    };
    parsed.map_err(|(error, payload_only)| CorruptLine {
        line: number,
        error,
        payload_only,
    })
}

type Fault = (String, bool);

/// A line of the first versions, which held a bare event, or one that is not whole.
fn parse_fields(mut fields: JsonObject, number: u64) -> Result<EventEnvelope, Fault> {
    let line = |error: &str| (error.to_owned(), false);
    if !fields.contains_key("event") || !fields.contains_key("seq") {
        let name = fields.get("type").and_then(Value::as_str);
        let name = name.ok_or_else(|| line("event line has no type"))?;
        if !EVENT_TYPES.contains(&name) {
            return Err((format!("unknown event type: {name}"), false));
        }
        let session_id = fields.get("sessionId").and_then(Value::as_str);
        let session_id = session_id.unwrap_or("system").to_owned();
        return Ok(EventEnvelope {
            seq: number,
            ts: time::iso(0),
            schema_version: 0,
            event: event_of(fields, &session_id)?,
            session_id,
        });
    }
    let Some(Value::Object(event)) = fields.shift_remove("event") else {
        return Err(line("event must be an object"));
    };
    let frame = Frame::deserialize(Value::Object(fields)).map_err(|e| line(&e.to_string()))?;
    if let Some(fault) = frame_fault(&frame.ts, frame.schema_version, &frame.session_id) {
        return Err((fault, false));
    }
    if !event.get("type").is_some_and(Value::is_string) {
        return Err(line("event line has no type"));
    }
    Ok(EventEnvelope {
        seq: frame.seq,
        event: event_of(event, &frame.session_id)?,
        ts: frame.ts,
        schema_version: frame.schema_version,
        session_id: frame.session_id,
    })
}

fn frame_fault(ts: &str, schema_version: u32, session_id: &str) -> Option<String> {
    if !time::is_utc_datetime(ts) {
        return Some(format!("ts is not a time: {ts}"));
    }
    if schema_version == 0 {
        return Some("schemaVersion must be positive".to_owned());
    }
    session_id
        .is_empty()
        .then(|| "sessionId must not be empty".to_owned())
}

/// Early versions left the session out of some events; only an `error` may stay without one.
fn event_of(mut fields: JsonObject, session_id: &str) -> Result<Event, Fault> {
    let is_error = fields.get("type").is_some_and(|name| name == "error");
    if !is_error && !fields.get("sessionId").is_some_and(Value::is_string) {
        fields.insert("sessionId".to_owned(), session_id.into());
    }
    Event::deserialize(Value::Object(fields)).map_err(|error| (error.to_string(), true))
}

/// False for an event that this version does not know.
pub(crate) fn is_known(event: &Event) -> bool {
    !matches!(event.kind, EventKind::Unknown(_))
}
