//! What a run of the agent keeps in the window of the model: the history and its sizes, compaction,
//! rewinding, media for the model, the time of the run and its running calls.

mod carried_plan;
mod compaction;
mod history;
mod logs;
mod microcompact;
mod options;
mod recovery;
mod rewind;
mod run_clock;
mod shrink;
mod sizes;
mod summary;
mod tool_batch;
mod tool_budget;
mod vision;

pub use compaction::{compact_context_if_needed, compactable};
pub use fl_memory::{MemoryRuntime, PageRuntime};
pub use fl_ports::{CALL_CANCELLED, CallScope, ToolCalls};
pub use history::{ChatHistory, HistoryEdit};
pub use options::*;
pub use rewind::run_in_context_rewind;
pub use run_clock::{PacedClock, TimeSource};
pub use sizes::{context_estimate, deep_keep_tokens, effective_working_set_limit};
pub use summary::run_in_context_compaction;
pub use tool_batch::{deliver_tool_media, stamp_batch};
pub use vision::vision_messages;
