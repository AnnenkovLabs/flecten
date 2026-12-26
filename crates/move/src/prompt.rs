//! What the model of a chat that came from another computer has to know.

use std::path::Path;

use fl_base::{Result, prompt};
use fl_proto_services::moves::MoveMarkState;

use crate::mark::read_mark;

/// The id of the section of the prompt; the section is required.
pub const MOVED_SECTION_ID: &str = "chat-moved";

/// The text of the section, for a chat that arrived here.
pub fn moved_section(cwd: &Path, session_id: &str, folder: &Path) -> Result<Option<String>> {
    let Some(mark) = read_mark(cwd, session_id)?.map(|mark| mark.kept) else {
        return Ok(None);
    };
    if mark.mark.state != MoveMarkState::Arrived {
        return Ok(None);
    }
    let folder = folder.to_string_lossy();
    let mut text = prompt!("chat-moved.md", trim).into_owned();
    for (name, value) in [
        ("{{computer}}", mark.mark.peer.name.as_str()),
        ("{{from}}", mark.mark.peer.cwd.as_str()),
        ("{{folder}}", &folder),
    ] {
        text = text.replace(name, value);
    }
    if mark.submodules == Some(true) {
        text.push('\n');
        text.push_str(&prompt!("chat-moved-submodules.md", trim));
    }
    Ok(Some(text))
}
