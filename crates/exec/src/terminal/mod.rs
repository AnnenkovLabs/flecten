//! Terminals and background jobs of a session, and the shells they run.

mod buffer;
mod completion;
mod environment;
mod foreground;
mod host;
mod job;
mod job_log;
mod listeners;
mod manager;
mod output_log;
mod profiles;
mod pty;
mod report;
mod screen;
mod session;
mod settings;
mod shell;
mod shim;

use std::path::Path;

use fl_base::{Code, Error, Result};

pub use completion::{CommandCompletion, command_completion, command_with_completion};
pub use environment::{build_environment, build_interactive_environment};
pub use foreground::program_running;
pub use host::{Environment, outside_environment};
pub use manager::TerminalManager;
pub use output_log::ProcessOutputLog;
pub use profiles::{detect_default_user_shell, list_shell_profiles};
pub use report::{CommandReport, clean_terminal_stream_text, format_command_report};
pub use screen::Vt100Screen;
pub use settings::{default_terminal_settings, terminal_settings};
pub use shell::{resolve_shell, shell_command, shell_name};
pub use shim::spawn_command_spec;

/// Code of a terminal that could not start.
pub const TERMINAL_START_FAILED: Code = Code::new("terminal_start_failed");

/// Some ways to start a process take another folder when the wanted one is gone.
fn check_folder(cwd: &Path) -> Result<()> {
    if cwd.is_dir() {
        return Ok(());
    }
    Err(Error::invalid(format!(
        "Folder not found: {}",
        cwd.display()
    )))
}
