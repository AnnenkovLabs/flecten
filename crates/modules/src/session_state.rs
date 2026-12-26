//! Which modules a conversation asked for, kept in its folder.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use fl_base::fs::{read_optional, write_atomic, write_atomic_sync};
use fl_base::{Abort, BoxFuture, Error, Result, codes, hash, json, strings, task};
use fl_events::Message;
use fl_proto::check::{Issue, count};
use fl_proto::modules::{ModuleReference, module_id};
use serde::{Deserialize, Serialize};

const MAX_BYTES: u64 = 16_000;
const MAX_NAMES: usize = 32;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Saved {
    schema_version: u32,
    requested: Vec<String>,
}

impl Saved {
    fn new(requested: Vec<String>) -> Result<Self> {
        let saved = Self {
            schema_version: 1,
            requested,
        };
        saved.check()?;
        Ok(saved)
    }

    fn check(&self) -> Result<(), Issue> {
        if self.schema_version != 1 {
            return Err(Issue::at("", "schemaVersion", "Expected 1"));
        }
        count(self.requested.len(), 0, MAX_NAMES, "", "requested")?;
        self.requested
            .iter()
            .try_for_each(|name| module_id(name, "", "requested"))
    }
}

fn state_path(cwd: &Path, session_id: &str) -> Result<PathBuf> {
    let valid = (1..=200).contains(&session_id.len())
        && session_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if !valid {
        return Err(Error::invalid("Invalid module session id"));
    }
    let sessions = cwd.join(".flecten").join("sessions");
    Ok(sessions.join(session_id).join("modules.json"))
}

fn saved(cwd: &Path, session_id: &str) -> Result<Option<Vec<String>>> {
    let bytes = match read_optional(&state_path(cwd, session_id)?, MAX_BYTES) {
        Ok(Some(bytes)) => bytes,
        Ok(None) => return Ok(None),
        Err(error) if error.code == codes::TOO_LARGE => {
            return Err(Error::invalid("Module session state exceeds 16 KB"));
        }
        Err(error) => return Err(error),
    };
    let state: Saved = json::parse_as(&strings::lossy(bytes))?;
    state.check()?;
    Ok(Some(state.requested))
}

/// The owner of a shared conversation takes over what a participant had asked for, unless it has a
/// state of its own.
pub(crate) fn inherit(
    cwd: PathBuf,
    owner: String,
    participant: String,
) -> BoxFuture<'static, Result<()>> {
    let work = move || {
        if saved(&cwd, &owner)?.is_some() {
            return Ok(());
        }
        let Some(requested) = saved(&cwd, &participant)? else {
            return Ok(());
        };
        let path = state_path(&cwd, &owner)?;
        let text = serde_json::to_vec(&Saved::new(requested)?)?;
        let temporary = path.with_file_name(format!("modules.json.{}.migration", hash::uuid()));
        write_atomic_sync(&temporary, &text, Some(0o600))?;
        // A link never replaces a state that was saved meanwhile, not even an empty one.
        let linked = fs::hard_link(&temporary, &path);
        let _ = fs::remove_file(&temporary);
        match linked {
            Err(error) if error.kind() != ErrorKind::AlreadyExists => {
                Err(Error::file("write", &path, error))
            }
            _ => Ok(()),
        }
    };
    task::blocking("module session state", Box::new(work))
}

/// The names saved for the conversation.
pub(crate) fn load(
    cwd: PathBuf,
    session_id: String,
) -> BoxFuture<'static, Result<Option<Vec<String>>>> {
    task::blocking(
        "module session state",
        Box::new(move || saved(&cwd, &session_id)),
    )
}

/// What a history shows as asked for, which is all that a fork has. Nothing without a history.
pub(crate) fn delivered(history: &[Message]) -> Option<Vec<String>> {
    let references = last_references(history).unwrap_or_default().iter();
    let requested = references.filter(|reference| reference.requested);
    let names = requested.map(|reference| reference.name.clone()).collect();
    (!history.is_empty()).then_some(names)
}

pub(crate) fn save(
    cwd: &Path,
    session_id: &str,
    requested: Vec<String>,
    signal: &Abort,
) -> BoxFuture<'static, Result<()>> {
    let ready = || {
        let path = state_path(cwd, session_id)?;
        Ok((path, serde_json::to_vec(&Saved::new(requested)?)?))
    };
    match ready() {
        Ok((path, text)) => write_atomic(&path, text, Some(0o600), signal),
        Err(error) => Box::pin(std::future::ready(Err(error))),
    }
}

/// The modules of the last message that names them.
pub(crate) fn last_references(history: &[Message]) -> Option<&[ModuleReference]> {
    history.iter().rev().find_map(|message| match message {
        Message::User(user) => user.module_references.as_deref(),
        Message::Tool(tool) => tool.module_references.as_deref(),
        Message::Assistant(_) => None,
    })
}
