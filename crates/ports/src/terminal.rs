//! Terminals and jobs of a session.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use fl_base::json::JsonObject;
use fl_base::{BoxFuture, Result};
use fl_events::event::RunRole;
use serde::Serialize;

use crate::{Job, JobFinalizer, JobOptions, JobSnapshot, OsSandbox, Subscription};

/// Ports a sandboxed command may open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalPorts {
    pub min: u16,
    pub max: u16,
}

/// Limits of the processes of one terminal or job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalLimits {
    pub max_processes: u32,
    pub max_memory_bytes: u64,
    /// `None` allows every port.
    pub ports: Option<TerminalPorts>,
}

/// The terminal settings with every default filled in. `fl-exec` makes them from the configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct TerminalSettings {
    pub shell: String,
    pub env_allowlist: Vec<String>,
    pub scrollback: u32,
    /// How long a foreground command of the terminal tool is waited for.
    pub command_timeout: Duration,
    pub session_timeout: Option<Duration>,
    pub job_wait: Duration,
    pub job_timeout: Option<Duration>,
    pub ansi: bool,
    /// Whether the end of a job is told to the model.
    pub notifications: bool,
    pub default_persistent: bool,
    pub max_log_bytes: usize,
    pub limits: TerminalLimits,
}

/// A terminal to open; what is absent comes from the settings.
#[derive(Debug, Clone, Default)]
pub struct TerminalStart {
    pub cwd: PathBuf,
    pub shell: Option<String>,
    pub title: Option<String>,
    /// A shell of the user: its own environment, login arguments and full job control.
    pub interactive: bool,
    pub env: BTreeMap<String, String>,
    pub env_allowlist: Option<Vec<String>>,
    pub ansi: Option<bool>,
    pub limits: Option<TerminalLimits>,
    pub cols: Option<u16>,
    pub rows: Option<u16>,
    pub scrollback: Option<u32>,
    pub timeout: Option<Duration>,
    pub sandbox: Option<Arc<OsSandbox>>,
}

/// A terminal at one moment.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalSnapshot {
    pub id: String,
    pub cwd: String,
    pub cols: u16,
    pub rows: u16,
    pub scrollback: u32,
    /// Output with its control sequences.
    pub output: String,
    /// The screen with its scrollback as text.
    pub plain_text: String,
    pub truncated: bool,
    pub dropped_lines: u64,
    pub truncation_marker: Option<String>,
    pub running: bool,
    pub started_at: i64,
    pub exit_code: Option<i32>,
    pub signal: Option<String>,
    pub timed_out: bool,
    pub error: Option<String>,
}

/// What a terminal tells its listeners.
#[derive(Debug, Clone, PartialEq)]
pub enum TerminalEvent {
    Data {
        data: String,
        plain_text: String,
        truncated: bool,
    },
    Exit {
        exit_code: Option<i32>,
        signal: Option<String>,
        timed_out: bool,
    },
    Error {
        message: String,
    },
}

/// How a process is told to end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KillSignal {
    Interrupt,
    Terminate,
    Kill,
}

/// An open terminal.
pub trait TerminalSession: Send + Sync {
    fn id(&self) -> &str;

    fn pid(&self) -> Option<u32>;

    /// Program of the shell; decides how a command is quoted.
    fn shell_path(&self) -> &str;

    fn write(&self, data: &str) -> Result<()>;

    fn resize(&self, cols: u16, rows: u16) -> Result<()>;

    /// Signals the process and its children.
    fn kill(&self, signal: KillSignal);

    fn on_event(&self, listener: Arc<dyn Fn(&TerminalEvent) + Send + Sync>) -> Subscription;

    /// Position of the end of the output; it only grows.
    fn output_cursor(&self) -> u64;

    /// Output after a position, as far as it is still kept.
    fn output_since(&self, cursor: u64) -> String;

    fn snapshot(&self) -> TerminalSnapshot;

    /// Whether the program in front waits for input. Always false where the system cannot tell.
    fn waits_for_input(&self) -> BoxFuture<'static, bool>;

    /// Ends the process and waits for it. Close a terminal through `Terminals::close`.
    fn dispose(&self) -> BoxFuture<'static, ()>;
}

/// What happens to the terminals and jobs of a session.
#[derive(Clone)]
pub enum TerminalsEvent {
    JobStarted {
        job: JobSnapshot,
    },
    /// `extra` is what the finalizer gave; `notify` is the setting for telling the model.
    JobCompleted {
        job: JobSnapshot,
        notify: bool,
        extra: Option<JsonObject>,
    },
    SessionCreated {
        session: Arc<dyn TerminalSession>,
        title: Option<String>,
    },
    SessionClosed {
        id: String,
    },
}

/// The terminals and jobs of a session.
pub trait Terminals: Send + Sync {
    fn settings(&self) -> TerminalSettings;

    /// New settings hold for terminals and jobs started from now on.
    fn configure(&self, settings: TerminalSettings);

    /// Opens a terminal; an id in use is an error.
    fn create(&self, id: &str, start: TerminalStart) -> Result<Arc<dyn TerminalSession>>;

    fn get(&self, id: &str) -> Option<Arc<dyn TerminalSession>>;

    fn list(&self) -> Vec<Arc<dyn TerminalSession>>;

    /// Ends a terminal; nothing happens for an unknown id.
    fn close<'a>(&'a self, id: &'a str) -> BoxFuture<'a, ()>;

    /// Ends everything except persistent jobs, which go on without a listener.
    fn close_all(&self) -> BoxFuture<'static, ()>;

    /// Starts a job. A command that cannot start is a job that failed.
    fn start_job(
        &self,
        command: &str,
        options: JobOptions,
        finalize: Option<JobFinalizer>,
    ) -> Arc<dyn Job>;

    fn get_job(&self, id: &str) -> Option<Arc<dyn Job>>;

    fn list_jobs(&self) -> Vec<Arc<dyn Job>>;

    /// Waits until the finalizer of a job ran and its `JobCompleted` went out.
    fn settled_job(&self, id: &str) -> BoxFuture<'static, ()>;

    fn on_event(&self, listener: Arc<dyn Fn(&TerminalsEvent) + Send + Sync>) -> Subscription;
}

/// Terminals the agent opened, so that the app can show them.
#[derive(Clone)]
pub enum TerminalLifecycle {
    Created {
        session_id: String,
        role: Option<RunRole>,
        id: String,
        title: Option<String>,
        session: Arc<dyn TerminalSession>,
        close: CloseTerminal,
    },
    Closed {
        session_id: String,
        role: Option<RunRole>,
        id: String,
    },
}

/// Closes exactly the terminal it was made for.
pub type CloseTerminal = Arc<dyn Fn() -> BoxFuture<'static, Result<()>> + Send + Sync>;

/// Why a watched command is no longer watched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalWatchEnd {
    Finished,
    WaitingInput,
    Timeout,
}

/// Lets the watchdog of a Worker close the terminal whose command runs now. Call the returned
/// closure when the command is over.
pub type WatchTerminal = Arc<
    dyn Fn(
            Arc<dyn TerminalSession>,
            CloseTerminal,
        ) -> Box<dyn FnOnce(TerminalWatchEnd) + Send + Sync>
        + Send
        + Sync,
>;
