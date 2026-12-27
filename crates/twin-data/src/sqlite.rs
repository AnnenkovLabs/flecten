//! Fixed read-only queries for the published OpenCode, Kilo and Hermes stores.

use std::collections::HashMap;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use fl_base::json::js_number;
use fl_base::{Abort, Error, Result, utf16};
use fl_proto_services::twin::TwinSourceId;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags, Row};
use serde_json::Value;

use crate::formats::recorded_at;
use crate::records::{Block, read};
use crate::sources::{SourceMessage, clip_words, safe, session_key};

const MAX_DATABASE: u64 = 8 * 1024 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq)]
enum Schema {
    OpenCodeV1,
    OpenCodeV2,
    Hermes,
}

fn failed(error: rusqlite::Error) -> Error {
    Error::internal(format!("Session database could not be read: {error}"))
}

fn open(path: &Path) -> Result<Option<Connection>> {
    let info = match fs::symlink_metadata(path) {
        Ok(info) => info,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(Error::file("read", path, error)),
    };
    if !info.is_file() || info.len() > MAX_DATABASE {
        return Ok(None);
    }
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    Connection::open_with_flags(path, flags)
        .map(Some)
        .map_err(failed)
}

/// The columns of a table; `table` is one of the fixed names below.
fn columns(db: &Connection, table: &str) -> Result<Vec<String>> {
    let mut statement = db
        .prepare(&format!("PRAGMA table_info({table})"))
        .map_err(failed)?;
    statement
        .query_map([], |row| row.get("name"))
        .and_then(Iterator::collect)
        .map_err(failed)
}

fn has(columns: &[String], names: &[&str]) -> bool {
    names.iter().all(|name| columns.iter().any(|c| c == name))
}

fn schema(db: &Connection, id: TwinSourceId) -> Result<Option<Schema>> {
    Ok(match id {
        TwinSourceId::Opencode | TwinSourceId::Kilo => {
            if has(&columns(db, "message")?, &["id", "session_id", "data"])
                && has(&columns(db, "part")?, &["id", "message_id", "data"])
            {
                Some(Schema::OpenCodeV1)
            } else {
                let v2 = columns(db, "session_message")?;
                has(&v2, &["id", "session_id", "type", "data"]).then_some(Schema::OpenCodeV2)
            }
        }
        TwinSourceId::Hermes => has(
            &columns(db, "messages")?,
            &["id", "session_id", "role", "content"],
        )
        .then_some(Schema::Hermes),
        _ => None,
    })
}

/// The condition that leaves out the sessions of subagents and services.
fn own_sessions(db: &Connection, schema: Schema, alias: &str) -> Result<String> {
    if schema == Schema::Hermes {
        let sessions = columns(db, "sessions")?;
        let mut checks = Vec::new();
        if has(&columns(db, "messages")?, &["display_kind"]) {
            checks.push(format!("{alias}.display_kind IS NULL"));
        }
        let service = "IN ('subagent', 'internal', 'service', 'cron')";
        let marks: Vec<String> = [
            ("parent_session_id", "IS NOT NULL"),
            ("source", service),
            ("created_source", service),
        ]
        .into_iter()
        .filter(|(column, _)| has(&sessions, &[column]))
        .map(|(column, test)| format!("s.{column} {test}"))
        .collect();
        if has(&sessions, &["id"]) && !marks.is_empty() {
            checks.push(format!(
                "NOT EXISTS (SELECT 1 FROM sessions s WHERE s.id = {alias}.session_id AND ({}))",
                marks.join(" OR ")
            ));
        }
        return Ok(if checks.is_empty() {
            "1 = 1".to_owned()
        } else {
            checks.join(" AND ")
        });
    }
    let sessions = columns(db, "session")?;
    if has(&sessions, &["id", "parent_id"]) {
        let parent = if has(&sessions, &["data"]) {
            "(s.parent_id IS NOT NULL OR json_extract(s.data, '$.parentID') IS NOT NULL)"
        } else {
            "s.parent_id IS NOT NULL"
        };
        return Ok(format!(
            "NOT EXISTS (SELECT 1 FROM session s WHERE s.id = {alias}.session_id AND {parent})"
        ));
    }
    if has(&columns(db, "session_v2")?, &["id", "parent_id"]) {
        return Ok(format!(
            "NOT EXISTS (SELECT 1 FROM session_v2 s WHERE s.id = {alias}.session_id AND s.parent_id IS NOT NULL)"
        ));
    }
    Ok("1 = 1".to_owned())
}

/// How many sessions of the person a store holds, or nothing when it is no supported store.
pub(crate) fn scan_database(id: TwinSourceId, path: &Path) -> Result<Option<u64>> {
    let Some(db) = open(path)? else {
        return Ok(None);
    };
    let Some(schema) = schema(&db, id)? else {
        return Ok(None);
    };
    let (table, human) = match schema {
        Schema::OpenCodeV1 => ("message", "json_extract(m.data, '$.role') = 'user'"),
        Schema::OpenCodeV2 => ("session_message", "m.type = 'user'"),
        Schema::Hermes => ("messages", "m.role = 'user'"),
    };
    let filter = own_sessions(&db, schema, "m")?;
    let sql = format!(
        "SELECT count(DISTINCT m.session_id) AS count FROM {table} m WHERE {human} AND {filter}"
    );
    db.query_row(&sql, [], |row| row.get::<_, i64>(0))
        .map(|count| Some(count.max(0) as u64))
        .map_err(failed)
}

struct Stored {
    session: String,
    reference: String,
    data: String,
    metadata: Option<String>,
}

fn stored(row: &Row<'_>) -> rusqlite::Result<Stored> {
    let reference = match row.get_ref("reference")? {
        ValueRef::Integer(value) => value.to_string(),
        ValueRef::Real(value) => js_number(value),
        _ => row.get("reference")?,
    };
    Ok(Stored {
        session: row.get("session")?,
        reference,
        data: row.get("data")?,
        metadata: row.get("metadata")?,
    })
}

fn flag(value: &Value, key: &str) -> bool {
    value[key].as_bool() == Some(true)
}

/// The role and text of one row, or nothing when the row is not a message a person or model wrote.
fn spoken(schema: Schema, row: &Stored) -> Option<(bool, String)> {
    let data: Value = serde_json::from_str(&row.data).ok()?;
    let user = |role: &str| match role {
        "user" => Some(true),
        "assistant" => Some(false),
        _ => None,
    };
    let text = |value: &Value| value.as_str().map(str::to_owned);
    let typed = |value: &Value| !flag(value, "synthetic") && !flag(value, "ignored");
    match schema {
        Schema::OpenCodeV2 => {
            if user(row.metadata.as_deref()?)? {
                typed(&data)
                    .then(|| text(&data["text"]))
                    .flatten()
                    .map(|t| (true, t))
            } else {
                let parts: Vec<Block> = read(&data["content"])?;
                let text: Vec<String> = parts
                    .into_iter()
                    .filter(|part| part.kind == "text")
                    .filter_map(|part| part.text.filter(|text| !text.is_empty()))
                    .collect();
                Some((false, text.join("\n")))
            }
        }
        Schema::OpenCodeV1 => {
            let metadata: Value = serde_json::from_str(row.metadata.as_deref()?).ok()?;
            let role = user(metadata["role"].as_str()?)?;
            (data["type"] == "text" && typed(&data))
                .then(|| text(&data["text"]))
                .flatten()
                .map(|t| (role, t))
        }
        Schema::Hermes => Some((user(data["role"].as_str()?)?, text(&data["content"])?)),
    }
}

/// Every message of the person in a store, each with the reply that came before it.
pub(crate) fn read_database(
    id: TwinSourceId,
    path: &Path,
    secrets: &[String],
    abort: &Abort,
) -> Result<Vec<SourceMessage>> {
    abort.check()?;
    let Some(db) = open(path)? else {
        return Ok(Vec::new());
    };
    let Some(schema) = schema(&db, id)? else {
        return Err(Error::invalid("Unsupported session database schema"));
    };
    let has_time = schema == Schema::Hermes && has(&columns(&db, "messages")?, &["timestamp"]);
    let time = if has_time {
        ", 'timestamp', m.timestamp"
    } else {
        ""
    };
    let sql = match schema {
        Schema::OpenCodeV2 => format!(
            "SELECT message.session_id AS session, message.id AS reference, message.data AS data, message.type AS metadata FROM session_message AS message WHERE message.type IN ('user', 'assistant') AND {} ORDER BY message.rowid ASC",
            own_sessions(&db, schema, "message")?
        ),
        Schema::OpenCodeV1 => format!(
            "SELECT message.session_id AS session, part.id AS reference, part.data AS data, message.data AS metadata FROM part JOIN message ON part.message_id = message.id WHERE json_extract(message.data, '$.role') IN ('user', 'assistant') AND json_extract(part.data, '$.type') = 'text' AND {} ORDER BY part.rowid ASC",
            own_sessions(&db, schema, "message")?
        ),
        Schema::Hermes => format!(
            "SELECT m.session_id AS session, m.id AS reference, json_object('role', m.role, 'content', m.content{time}) AS data, NULL AS metadata FROM messages AS m WHERE m.role IN ('user', 'assistant') AND {} ORDER BY m.rowid ASC",
            own_sessions(&db, schema, "m")?
        ),
    };
    let mut statement = db.prepare(&sql).map_err(failed)?;
    let rows = statement.query_map([], stored).map_err(failed)?;
    let mut found = Vec::new();
    let mut preceding: HashMap<String, String> = HashMap::new();
    for row in rows {
        abort.check()?;
        let row = match row {
            Ok(row) => row,
            // A row with a missing column is no message.
            Err(rusqlite::Error::InvalidColumnType(..)) => continue,
            Err(error) => return Err(failed(error)),
        };
        let Some((user, text)) = spoken(schema, &row) else {
            continue;
        };
        if !user {
            preceding.insert(row.session, safe(utf16::tail(&text, 4000), secrets));
            continue;
        }
        let text = clip_words(fl_base::strings::trim(&safe(&text, secrets)));
        if text.is_empty() {
            continue;
        }
        let said_at = [Some(&row.data), row.metadata.as_ref()]
            .into_iter()
            .flatten()
            .filter_map(|json| serde_json::from_str::<Value>(json).ok())
            .find_map(|value| recorded_at(&value));
        let identity = text.clone();
        let mut message = SourceMessage::new(
            id,
            session_key(&row.session),
            format!("{}#{}", path.display(), row.reference),
            text,
            &identity,
        );
        message.preceding_assistant = preceding.get(&row.session).cloned();
        message.said_at = said_at;
        found.push(message);
    }
    Ok(found)
}
