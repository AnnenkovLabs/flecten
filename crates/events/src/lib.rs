//! The data language of the core: events, commands, messages and the queue, with the plain types
//! that more than one subsystem reads. Everything that runs lives in the crates above.

pub mod approval;
pub mod attachment;
mod audio;
pub mod command;
pub mod context_reference;
pub mod context_summary;
pub mod difficulty;
pub mod event;
pub mod hooks;
pub mod image;
pub mod inline_images;
pub mod job;
pub mod mcp_status;
pub mod media;
pub mod memory;
pub mod memory_command;
pub mod message;
pub mod message_time;
pub mod module_surface;
mod number;
pub mod page_command;
pub mod prompt_stamp;
pub mod provider;
pub mod queue;
pub mod run_result;
mod shared;
pub mod spec;
pub mod storage;
pub mod subagent;
pub mod todo;
pub mod tool;
pub mod usage;
mod user_message;
pub mod vision;

pub use command::{Command, RoutedCommand};
pub use event::{Event, EventKind, LoopEvent};
pub use fl_proto::{Issue, Validate};
pub use message::{AssistantMessage, ImagePart, Message, SentEffort, ToolMessage, UserMessage};
pub use run_result::{BudgetView, RunResult, RunStopReason};
pub use tool::{ToolCall, ToolResult};
pub use usage::{Usage, UsagePrice};
pub use user_message::is_user_message;
