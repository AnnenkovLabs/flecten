//! `move.json` of a session: where the chat is, with what only this computer needs to remember.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use fl_base::fs::{read_text, write_atomic_sync};
use fl_base::paths::session_paths;
use fl_base::{BoxFuture, Error, Result, json};
use fl_events::storage::MovedChat;
use fl_ports::refusal;
use fl_proto::Validate;
use fl_proto_services::moves::{MoveMark, MoveMarkState};
use fl_store::events::{MARK_FILE, with_session_index};
use serde::{Deserialize, Serialize};

use crate::error::CHAT_MOVED;

const MAX_MARK: u64 = 1024 * 1024;

/// The branch the work had where it came from, when it got another name here.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Renamed {
    #[serde(deserialize_with = "Option::deserialize")]
    pub from: Option<String>,
    pub to: String,
}

/// A mark without the one it replaced.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MarkKept {
    #[serde(flatten)]
    pub mark: MoveMark,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub submodules: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub renamed: Option<Renamed>,
    /// Ignored files that left with the chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carried: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    #[serde(flatten)]
    pub kept: MarkKept,
    /// The mark a `leaving` chat had before, to give it back when the move fails.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous: Option<Box<MarkKept>>,
}

impl Mark {
    fn check(&mut self) -> Result<()> {
        let previous = self
            .previous
            .as_mut()
            .map(|kept| kept.mark.validate("previous"));
        self.kept
            .mark
            .validate("")
            .and(previous.unwrap_or(Ok(())))
            .map_err(|issue| {
                Error::invalid(format!("{MARK_FILE}: {} {}", issue.path, issue.message))
            })
    }
}

/// Where the mark of a session is.
pub fn mark_path(cwd: &Path, session_id: &str) -> Result<PathBuf> {
    Ok(session_paths(cwd, session_id)?.session.join(MARK_FILE))
}

/// A damaged mark fails: a chat that may have moved never runs on a guess.
pub fn read_mark(cwd: &Path, session_id: &str) -> Result<Option<Mark>> {
    let path = mark_path(cwd, session_id)?;
    if let Err(error) = fs::symlink_metadata(&path)
        && error.kind() == ErrorKind::NotFound
    {
        return Ok(None);
    }
    let mut mark: Mark = json::parse_as(&read_text(&path, MAX_MARK)?)?;
    mark.check()?;
    Ok(Some(mark))
}

/// Writes or removes the mark, and tells the list of chats in the same turn.
pub fn write_mark(
    cwd: &Path,
    session_id: &str,
    mark: Option<Mark>,
) -> BoxFuture<'static, Result<()>> {
    let path = mark_path(cwd, session_id);
    let id = session_id.to_owned();
    let cwd = cwd.to_owned();
    Box::pin(async move {
        let path = path?;
        // One lock with the chat list, so a listing or a rescan never sees the two apart.
        let work = Box::new(move |index: &fl_store::events::SessionIndex| {
            let Some(mut mark) = mark else {
                match fs::remove_file(&path) {
                    Err(error) if error.kind() != ErrorKind::NotFound => {
                        return Err(Error::file("remove", &path, error));
                    }
                    _ => return index.keep_moved(&id, None),
                }
            };
            mark.check()?;
            let text = format!("{}\n", serde_json::to_string(&mark)?);
            // The list is told first: a crash in between leaves a name that listing checks against
            // the file.
            let MoveMark { state, peer, .. } = mark.kept.mark;
            index.keep_moved(&id, Some(MovedChat { state, peer }))?;
            write_atomic_sync(&path, text.as_bytes(), Some(0o600))
        });
        with_session_index(&cwd, work).await
    })
}

/// Refuses a turn or a history change on a chat whose live copy is elsewhere. `states` are
/// `leaving` and `left` for a turn.
pub fn assert_stays(cwd: &Path, session_id: &str, states: &[MoveMarkState]) -> Result<()> {
    let Some(mark) = read_mark(cwd, session_id)? else {
        return Ok(());
    };
    let mark = mark.kept.mark;
    if !states.contains(&mark.state) {
        return Ok(());
    }
    let name = mark.peer.name;
    let message = if mark.state == MoveMarkState::Leaving {
        format!("This chat is moving to {name}.")
    } else {
        format!("This chat moved to {name}. Continue it there.")
    };
    Err(refusal(CHAT_MOVED, &message))
}
