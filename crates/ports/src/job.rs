//! Background commands of a session.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use fl_base::json::JsonObject;
use fl_base::{BoxFuture, Result};
use fl_events::ToolResult;
use fl_events::job::{JobStatus, JobView};
use serde::Serialize;

use crate::{
    OsSandbox, OutputChannel, OutputGuard, ProtectText, Subscription, TextSink, ToolContext,
};

/// How a job runs.
#[derive(Default)]
pub struct JobOptions {
    pub cwd: PathBuf,
    pub env: BTreeMap<String, String>,
    /// Goes on after the session ends.
    pub persistent: bool,
    /// `None`: the limit of the settings; `Some(None)`: none at all.
    pub timeout: Option<Option<Duration>>,
    /// The job fails to start when this confinement is not available.
    pub sandbox: Option<Arc<OsSandbox>>,
    /// Holds the output back until the job ends; then the log gets what the guard lets through.
    pub output_guard: Option<Box<dyn OutputGuard>>,
    /// Cleans every text of a snapshot before anyone sees it: command, folder, log and error.
    pub protect: Option<ProtectText>,
    /// Standard output as it arrives.
    pub on_output: Option<TextSink>,
    /// Gets the whole output, of which the job itself keeps only the end.
    pub full_output: Option<Arc<dyn OutputFile>>,
}

/// The output of one command on disk, without secrets.
pub trait OutputFile: Send + Sync {
    fn path(&self) -> &Path;

    fn write<'a>(&'a self, text: &'a str, channel: OutputChannel) -> BoxFuture<'a, Result<()>>;

    /// Writes what was held back and brings the file to the disk.
    fn close(&self) -> BoxFuture<'static, Result<()>>;
}

/// A job at one moment.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobSnapshot {
    /// `job-1` and on.
    pub id: String,
    pub command: String,
    pub cwd: String,
    pub status: JobStatus,
    pub pid: Option<u32>,
    pub started_at: i64,
    pub finished_at: Option<i64>,
    pub exit_code: Option<i32>,
    /// Name of the signal that ended it, such as `SIGTERM`.
    pub signal: Option<String>,
    pub timed_out: bool,
    pub persistent: bool,
    /// The end of the output, within the limit of the settings.
    pub log: String,
    pub log_bytes: u64,
    pub dropped_bytes: u64,
    pub truncated: bool,
    pub error: Option<String>,
}

impl JobSnapshot {
    /// What the model and the UI see of the job at `now`, in milliseconds: everything but the log.
    pub fn view(&self, now: i64) -> JobView {
        JobView {
            id: self.id.clone(),
            command: self.command.clone(),
            cwd: self.cwd.clone(),
            status: self.status,
            pid: self.pid,
            started_at: self.started_at,
            finished_at: self.finished_at,
            duration_ms: (self.finished_at.unwrap_or(now) - self.started_at) as f64,
            exit_code: self.exit_code.map(f64::from),
            signal: self.signal.clone(),
            timed_out: self.timed_out,
            log_bytes: self.log_bytes,
            error: self.error.clone(),
        }
    }
}

/// A job after a wait.
#[derive(Debug, Clone, PartialEq)]
pub struct JobWait {
    pub job: JobSnapshot,
    /// It still ran when the time was over.
    pub timed_out: bool,
}

/// Runs after the job ended and before its `Completed` event; the object goes into the event.
pub type JobFinalizer =
    Box<dyn FnOnce(JobSnapshot) -> BoxFuture<'static, Option<JsonObject>> + Send>;

/// A background command.
pub trait Job: Send + Sync {
    fn snapshot(&self) -> JobSnapshot;

    /// Waits until it ends or the time is over; `None` waits as long as the settings say.
    fn wait(&self, timeout: Option<Duration>) -> BoxFuture<'static, JobWait>;

    /// Ends the process with all its children and waits for it.
    fn stop(&self) -> BoxFuture<'static, JobSnapshot>;

    /// Called once when the job ends, at once when it already has.
    fn on_finished(&self, listener: Box<dyn FnOnce(JobSnapshot) + Send + Sync>) -> Subscription;

    /// The file with the whole output, when the job writes one.
    fn full_output(&self) -> Option<PathBuf> {
        None
    }
}

/// A command as a feature of the app runs it: with the checks, checkpoints and wording of bash.
#[derive(Clone)]
pub struct ShellRun {
    pub command: String,
    /// Relative to the folder of the session; that folder when absent.
    pub cwd: Option<String>,
    /// Returns once the job started, with its id in `data`.
    pub background: bool,
    pub timeout: Option<Duration>,
    pub persistent: bool,
    pub on_output: Option<TextSink>,
}

/// The bash tool for callers that are not the model.
pub trait Shell: Send + Sync {
    /// Runs a command that is already authorized.
    fn run(&self, run: ShellRun, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>>;
}
