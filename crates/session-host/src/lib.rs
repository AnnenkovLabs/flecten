//! The sessions of a workspace: who runs, what was written down, what goes on after a crash, and
//! how a second process shares them.

mod clean;
mod event_journal;
mod history_pages;
mod leaf;
mod line_origin;
mod message_attachments;
mod message_branches;
mod pool;
mod recovery;
mod session_export;
mod session_files;
mod session_history;
mod session_pages;
mod session_replay;
mod sidecar;
mod storage;
mod summary_interactions;
mod timer;

pub use event_journal::EventJournal;
pub use history_pages::HistoryPages;
pub use line_origin::{LineOrigins, ListedSession};
pub use message_attachments::{AttachmentSource, PrepareAttachments};
pub use message_branches::{MessageBranches, MessageEdit, MessageEditOptions, MessageHistory};
pub use pool::Pool;
pub use recovery::{InterruptedRun, auto_resumable, interrupted_progress, mark_interrupted};
pub use session_export::export_session;
pub use session_files::connect_session_files;
pub use session_history::{ForgetSession, SavedSessions};
pub use session_pages::session_pages;
pub use session_replay::{ReplaySkills, session_model_history};
pub use sidecar::*;
pub use storage::{EventLogs, PrepareStorage, ServicesSource, SessionStorage};
