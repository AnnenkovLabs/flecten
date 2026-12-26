//! The browsers of the chats: one for each chat, all of them in one helper process that the core
//! starts and ends. The core keeps the logins, the history and the words around every tool; the
//! helper has the pages. `docs/RUST-JS-HOST.md` has the messages between them.

mod answers;
mod calls;
mod chat;
mod command;
mod guard;
mod helper;
#[cfg(target_os = "macos")]
mod left;
mod library;
mod life;
mod logins;
mod open;
mod pane;
mod profile;
mod programs;
mod reply;
mod report;
mod service;
mod tools;

pub use calls::Alive;
pub use command::browser_command;
pub use guard::{GuardedCall, HOLD_ALLOWANCE, ShowPicture, Work};
pub use library::library_command;
pub use logins::{Approve, AskedLogin};
pub use open::OpenRequest;
pub use programs::Programs;
pub use reply::{
    BrowserEvent, BrowserReply, BrowserView, Control, DevtoolsReply, FrameText, OpenedBy, Picture,
    Status,
};
pub use service::{BrowserLimits, BrowserOptions, BrowserService, CallOptions, OnBrowserEvent};
pub use tools::browser_tools;

use fl_base::Code;

/// Code of an error that the helper made.
pub const BROWSER_FAILED: Code = Code::new("browser_failed");
