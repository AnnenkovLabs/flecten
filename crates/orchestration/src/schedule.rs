//! Everything that brings a chat back by itself: saved schedules, wake-ups and background commands.

mod commands;
mod cron;
mod due;
mod edit;
mod inbox;
mod monitor;
mod prompt;
mod run;
mod service;
mod store;

use std::sync::Arc;

pub use commands::schedule_commands;
pub use service::{ScheduleOptions, ScheduleService};

/// Tells the time in epoch milliseconds.
pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;
