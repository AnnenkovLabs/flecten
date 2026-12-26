//! Journals of sessions, one JSON line per event, and the list that is built from them.

mod branches;
mod envelope;
mod facts;
mod fork;
mod fork_lines;
mod index;
mod lines;
mod log;
mod moved;
mod read;
mod replay;
mod scan;
mod sessions;

pub use branches::{
    BranchMessage, BranchProjection, ORIGINAL_BRANCH, PendingEdit, is_user_message,
    project_branches,
};
pub use envelope::{CorruptLine, SCHEMA_VERSION, TolerantRead, read_events, read_tolerant};
pub use facts::apply_attention;
pub use fork::fork_session;
pub use fork_lines::fork_page_references;
pub use index::{
    IndexWork, SESSION_INDEX_VERSION, SessionIndex, check_summary, session_index_path,
    with_session_index,
};
pub use log::DurableEventLog;
pub use moved::MARK_FILE;
pub use read::{read_session, read_summary};
pub use replay::{ReplayEvent, ReplayGap, ReplayResult, replay_messages};
pub use scan::is_valid_session_id;
pub use sessions::{
    assert_session_id, backfill_attention, delete_session, list_sessions, record_session_event,
    rename_session,
};

pub(crate) use envelope::{is_known, parse_line, pick_events};
pub(crate) use lines::each_line;
