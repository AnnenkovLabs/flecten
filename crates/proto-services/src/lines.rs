//! Contract of Lines, the teammate: the runtime, its tools and the window share it.

mod line;
mod messages;
mod state;
mod work;

pub use line::*;
pub use messages::*;
pub use state::*;
pub use work::*;

pub use crate::lines_acts::LINES_GATE_FAILED;

/// One workspace hosts every line: `<profile>/lines/`, each line under `<id>/`.
pub const LINES_HOME_DIR: &str = "lines";
/// Memory pages live in the personal Atlas space under `lines/<line id>/`.
pub const LINES_ATLAS_FOLDER: &str = "lines";
/// The line created on first start.
pub const LINES_FIRST_ID: &str = "lines";

/// The commands that the home of Lines answers, whichever workspace they were sent to.
pub const LINES_COMMANDS: [&str; 29] = [
    "lines.actions",
    "lines.event",
    "lines.feedback",
    "lines.github.comment",
    "lines.github.connect",
    "lines.github.disconnect",
    "lines.github.login",
    "lines.github.pulls",
    "lines.github.state",
    "lines.inbox.respond",
    "lines.line.create",
    "lines.line.delete",
    "lines.line.reorder",
    "lines.line.update",
    "lines.pause",
    "lines.read",
    "lines.resume",
    "lines.send",
    "lines.settings.change",
    "lines.skill.approve",
    "lines.skill.discard",
    "lines.snooze",
    "lines.state",
    "lines.threads.close",
    "lines.threads.save",
    "lines.undo",
    "lines.watches.delete",
    "lines.watches.run",
    "lines.watches.save",
];

/// A line's conversation is this session of the Lines workspace.
pub fn lines_session_id(line_id: &str) -> String {
    format!("line_{line_id}")
}

/// Line ids are lowercase words joined by hyphens, at most 40 characters.
pub fn lines_line_id(text: &str, path: &str, key: &str) -> Result<(), fl_proto::Issue> {
    let words = text.split('-').all(|word| {
        !word.is_empty()
            && word
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    });
    fl_proto::check::ensure(words && text.len() <= 40, path, key, "Invalid line id")
}
