//! Process trees: which processes a command started, what they use and how all of them end.

mod command;
mod exit;
mod limits;
mod monitor;
mod native;
#[cfg(unix)]
mod orphans;
mod output;
mod parent;
mod run;
mod scope;
mod tree;
mod usage;
mod windows;

pub use command::{CommandLine, HIDDEN_WINDOW};
pub use exit::ProcessExit;
pub use limits::{process_limit_allowance, resource_limit_violation, with_resource_limits};
pub use monitor::ResourceMonitor;
#[cfg(unix)]
pub use orphans::end_orphans;
pub use output::OutputEnds;
pub(crate) use output::read_in_order;
pub use parent::Parent;
pub use run::{CommandEnd, CommandOutput, CommandRun, OutputSink, run_command};
pub use scope::ProcessScope;
pub use tree::kill_process_tree;
pub use usage::ProcessUsage;

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) use native::tool_output;
#[cfg(target_os = "linux")]
pub(crate) use tree::numbered;

/// Windows ends what a command left with a look at its parents only.
#[cfg(not(unix))]
pub fn end_orphans() {}

/// How long output is read after a process ended: one that escaped may hold the pipes open.
pub(crate) const DRAIN: std::time::Duration = std::time::Duration::from_millis(500);

/// A process as the system lists it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ProcessEntry {
    pub pid: u32,
    pub parent: u32,
    /// Session on Linux, process group on macOS, zero on Windows.
    pub session: u32,
    /// Start time in clock ticks. Only Linux tells it.
    pub started: u64,
    /// Resident memory where the list itself has it: macOS and Windows.
    pub memory_bytes: u64,
}
