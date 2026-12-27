//! Chats that work side by side in one folder: nobody leads, nobody reports.

mod edits;
mod folder;
mod history;
mod known;
mod nearby;
mod service;
mod unread;

use fl_base::markdown::markdown_value;
use fl_base::redact::redact;
use fl_base::strings::trim;
use fl_base::utf16;

pub use service::{PeerDeps, PeerService};
pub(crate) use service::{last_user_message, stopped};

/// A chat that was active within this many milliseconds still counts as working beside others.
const HOUR: i64 = 60 * 60 * 1000;
const LINE_LIMIT: usize = 200;

/// The first line of a text, short and without secrets.
fn first_line(text: &str) -> String {
    let first = trim(text).split('\n').next().unwrap_or_default();
    markdown_value(utf16::head(&redact(first), LINE_LIMIT))
}
