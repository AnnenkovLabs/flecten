use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

use fl_base::strings::is_space;
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_ports::codes::SANDBOX_UNSUPPORTED;
use fl_ports::{OsSandbox, TerminalLimits};

use super::{SandboxDetection, sandbox_command, sandbox_temporary_directory};
use crate::process::{CommandEnd, CommandLine, CommandRun, OutputSink, run_command};

const OMITTED: &str = "\n[... middle output omitted; tail preserved below ...]\n";

/// Receives each piece of output; the process waits while its pipes are full.
pub type SandboxOutputSink = OutputSink;

/// A command to run confined.
pub struct SandboxedRun {
    pub command: CommandLine,
    pub cwd: PathBuf,
    pub sandbox: OsSandbox,
    /// Added to the variables that the sandbox lets through.
    pub environment: BTreeMap<String, String>,
    pub timeout: Duration,
    pub limits: Option<TerminalLimits>,
    /// When it fails the command goes on without it.
    pub on_output: Option<SandboxOutputSink>,
}

/// How a confined command ended.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SandboxedOutput {
    /// 124 after the time limit and 130 after an abort.
    pub exit_code: Option<i32>,
    /// Both pipes in the order of their arrival, without white space at the end.
    pub output: String,
    /// The middle of the output is missing.
    pub truncated: bool,
    pub timed_out: bool,
    pub aborted: bool,
    /// Why it was stopped, for the time limit and an abort.
    pub reason: Option<String>,
    /// The broken limit that ended it.
    pub resource_error: Option<String>,
}

/// Runs a command in the sandbox of the system until it ends, takes too long or `abort` fires.
/// `Err` has the code `SANDBOX_UNSUPPORTED` when it could not be confined and did not run.
pub fn run_sandboxed(
    run: SandboxedRun,
    detection: &SandboxDetection,
    abort: &Abort,
) -> BoxFuture<'static, Result<SandboxedOutput>> {
    let (detection, abort) = (detection.clone(), abort.clone());
    Box::pin(async move {
        let command = CommandRun {
            command: sandbox_command(run.command.clone(), &run.sandbox, &run.cwd, &detection)?,
            environment: sandbox_environment(&run, &detection),
            cwd: run.cwd,
            timeout: run.timeout,
            limits: run.limits,
            on_output: run.on_output,
        };
        let done = run_command(command, &abort).await.map_err(|error| {
            let kind = detection.kind.as_str();
            Error::new(
                SANDBOX_UNSUPPORTED,
                format!("Failed to start {kind}: {}.", error.message),
            )
        })?;
        let truncated = done.output.omitted() > 0;
        let mut output = done.output.text(OMITTED);
        output.truncate(output.trim_end_matches(is_space).len());
        let ended = SandboxedOutput {
            exit_code: done.exit.code,
            output,
            truncated,
            resource_error: done.resource_error,
            ..SandboxedOutput::default()
        };
        if ended.resource_error.is_some() {
            return Ok(ended);
        }
        Ok(match done.end {
            CommandEnd::Finished => ended,
            CommandEnd::TimedOut => SandboxedOutput {
                exit_code: Some(124),
                timed_out: true,
                reason: Some(format!(
                    "Command timed out after {}ms.",
                    run.timeout.as_millis()
                )),
                ..ended
            },
            CommandEnd::Aborted => SandboxedOutput {
                exit_code: Some(130),
                aborted: true,
                reason: Some("Command aborted.".to_owned()),
                ..ended
            },
        })
    })
}

/// The variables of this process that the sandbox lets through, and those of the run over them.
fn sandbox_environment(
    run: &SandboxedRun,
    detection: &SandboxDetection,
) -> BTreeMap<String, OsString> {
    let allowed = run.sandbox.env_allowlist.iter();
    let mut environment: BTreeMap<String, OsString> = allowed
        .filter_map(|name| Some((name.clone(), std::env::var_os(name)?)))
        .collect();
    let given = run.environment.iter();
    environment.extend(given.map(|(name, value)| (name.clone(), value.into())));
    environment.insert("PWD".to_owned(), run.cwd.clone().into());
    if let Some(folder) = sandbox_temporary_directory(&run.sandbox, detection) {
        environment.insert("TMPDIR".to_owned(), folder.into());
    }
    if let Some(folder) = &run.sandbox.temporary_directory {
        environment.insert("FLECTEN_SCRATCH".to_owned(), folder.into());
    }
    environment
}
