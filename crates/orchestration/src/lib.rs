//! What goes on beside the chat in front of the user: schedules, chats that lead others, and what
//! the chats of a folder know of each other.

mod chats;
mod json_file;
mod models;
mod peers;
mod schedule;
mod started;

use std::sync::Arc;

use fl_config::HarnessConfig;

pub use chats::{
    ApplyOrder, CapEngine, ChatDeps, ChatService, CodeTravel, FilesChanged, LandOrder, Landed,
    LedCaps, PackOrder, chat_commands,
};
pub use peers::{PeerDeps, PeerService};
pub use schedule::{Clock, ScheduleOptions, ScheduleService, schedule_commands};

/// Reads the settings in force now.
pub type ReadConfig = Arc<dyn Fn() -> Arc<HarnessConfig> + Send + Sync>;
