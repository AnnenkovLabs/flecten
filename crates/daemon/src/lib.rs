//! `flectend` with everything only the whole daemon knows (Lines, Flamewake, added computers,
//! remote control, the server link), its `host` command line, and the headless and ACP modes.

mod cli;
mod daemon;
mod flamewake;
mod host;
mod lines;

pub use cli::run_cli;
pub use daemon::{Daemon, DaemonOptions, RestartRequest, start_daemon};
pub use fl_daemon_core::set_runtime_program;
pub use host::run_host_cli;
