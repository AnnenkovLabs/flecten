//! Processes of the agent: commands, terminals, background jobs, the sandbox of the system and
//! git worktrees that work as sandboxes.

mod os_sandbox;
mod process;
pub mod sandbox;
mod terminal;

pub use os_sandbox::*;
pub use process::{
    CommandEnd, CommandLine, CommandOutput, CommandRun, HIDDEN_WINDOW, OutputEnds, OutputSink,
    Parent, ProcessExit, ProcessScope, ProcessUsage, ResourceMonitor, end_orphans,
    kill_process_tree, process_limit_allowance, resource_limit_violation, run_command,
    with_resource_limits,
};
pub use terminal::*;
