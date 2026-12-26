//! What a move to another computer left on a chat.

use std::path::Path;

use fl_base::{fs, json};
use fl_events::storage::MovedChat;

/// The mark of a move in the folder of a session.
pub const MARK_FILE: &str = "move.json";

const MAX_MARK: u64 = 1024 * 1024;

/// A mark that is missing or cannot be read says nothing.
pub(crate) fn moved_chat(session: &Path) -> Option<MovedChat> {
    let text = fs::read_text(&session.join(MARK_FILE), MAX_MARK).ok()?;
    json::parse_as(&text).ok()
}
