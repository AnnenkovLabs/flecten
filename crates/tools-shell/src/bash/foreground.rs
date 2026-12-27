//! A command that the call waits for.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use fl_base::Result;
use fl_events::ToolResult;
use fl_events::job::seconds;
use fl_exec::{
    CommandEnd, CommandRun, OutputSink, ProcessOutputLog, SandboxKind, SandboxedOutput,
    SandboxedRun, Unmade, clean_terminal_stream_text, default_terminal_settings, detect_sandbox,
    resolve_shell, run_command, run_sandboxed, shell_command,
};
use fl_ports::{
    ExecutionBoundary, OsSandbox, OutputChannel, PROTECTED_OUTPUT_TRUNCATED, ToolContext,
};
use fl_tool_util::prepare_scratch;
use serde::Serialize;
use serde_json::json;

use super::args::{BashArgs, MAX_TIMEOUT};
use crate::environment::{
    NON_INTERACTIVE, inherited, owned, scratch_variables, session_variables, with_scratch,
};
use crate::support::{failed, output_sink};

/// The data of a finished command, as the interface shows it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CommandData<'a> {
    kind: &'static str,
    command: &'a str,
    exit_code: Option<i32>,
    output: String,
    truncated: bool,
    timed_out: bool,
    aborted: bool,
    sandboxed: bool,
    duration_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    resource_error: Option<String>,
    /// Lines were folded away that only the full log still has.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    folded: bool,
}

/// Runs `command` in `cwd` until it ends, takes too long or the call is aborted.
pub(super) async fn run_foreground(
    args: &BashArgs,
    command: &str,
    cwd: &Path,
    context: &ToolContext,
) -> Result<ToolResult> {
    let named = args.cwd.as_deref().unwrap_or(".");
    match tokio::fs::metadata(cwd).await {
        Ok(info) if info.is_dir() => {}
        Ok(_) => return Ok(failed(format!("Not a directory: {named}"))),
        Err(_) => return Ok(failed(format!("Working directory not found: {named}"))),
    }
    let limit = args
        .timeout_ms
        .map_or(context.limits.bash_timeout, |limit| {
            Duration::from_millis(limit).min(MAX_TIMEOUT)
        });
    let limit = limit.max(Duration::from_millis(1));
    prepare_scratch(context.scratch_dir.as_deref())?;
    let boundary = context.current_boundary();
    let confinement = boundary.os_sandbox.clone().filter(|policy| policy.enabled);
    let protection = context.provider_protection.as_ref();
    let log = Arc::new(
        ProcessOutputLog::open(
            &context.log_dir,
            &context.secrets,
            output_sink(context),
            protection.map(|protection| protection.output_guard()),
        )
        .await?,
    );
    let unmade = confinement
        .as_ref()
        .map(|policy| Unmade::of(&with_scratch(policy, context)));
    let started = Instant::now();
    let step = Step {
        command,
        cwd,
        limit,
        context,
        boundary: &boundary,
        log: &log,
    };
    let ended = match &confinement {
        Some(policy) => step.confined(policy).await,
        None => step.open().await,
    };
    // The output is worth more than its copy on a full disk.
    let logged = log.close().await.is_ok();
    let path = logged.then(|| log.path().to_string_lossy().into_owned());
    let mut data = CommandData {
        kind: "terminal",
        command,
        exit_code: None,
        output: String::new(),
        truncated: false,
        timed_out: false,
        aborted: false,
        sandboxed: false,
        duration_ms: 0,
        resource_error: None,
        folded: false,
    };
    let result = match ended {
        Err(error) => ToolResult {
            data: Some(json!(data)),
            ..failed(error)
        },
        Ok(ended) => {
            let code = ended.exit_code;
            data.output = clean_terminal_stream_text(&ended.output, code.map(i64::from));
            data.folded = data.output.lines().count() < ended.output.trim_end().lines().count();
            data.exit_code = code;
            data.truncated = ended.truncated;
            data.timed_out = ended.timed_out;
            data.aborted = ended.aborted;
            data.sandboxed = confinement.is_some();
            data.duration_ms = started.elapsed().as_millis() as u64;
            data.resource_error = ended.resource_error;
            if protection.is_some() && data.truncated {
                // A secret can stand across the gap, where nothing would find it.
                PROTECTED_OUTPUT_TRUNCATED.clone_into(&mut data.output);
            }
            if let Some(note) = unmade.as_ref().and_then(Unmade::note) {
                data.output.push_str(&note);
            }
            ToolResult {
                full_output_path: path,
                ..report(&data, limit)
            }
        }
    };
    Ok(match protection {
        Some(protection) => protection.vault().protect_result(result),
        None => result,
    })
}

fn report(data: &CommandData<'_>, limit: Duration) -> ToolResult {
    let took = seconds(data.duration_ms as f64);
    let code = data
        .exit_code
        .map_or_else(|| "none".to_owned(), |code| code.to_string());
    let note = if data.truncated {
        "[output truncated at 2MB]\n"
    } else {
        ""
    };
    let error = if let Some(error) = &data.resource_error {
        Some(error.clone())
    } else if data.aborted {
        Some(format!("Command aborted after {took}"))
    } else if data.timed_out {
        Some(format!("Command timed out after {}ms", limit.as_millis()))
    } else if data.exit_code != Some(0) {
        Some(format!("Command exited with code {code} after {took}"))
    } else {
        None
    };
    ToolResult {
        ok: error.is_none(),
        output: data.output.clone(),
        error,
        trailer: Some(format!("{note}[exit {code}, {took}]")),
        data: Some(json!(data)),
        ..ToolResult::default()
    }
}

/// One command with everything it runs in.
struct Step<'a> {
    command: &'a str,
    cwd: &'a Path,
    limit: Duration,
    context: &'a ToolContext,
    boundary: &'a ExecutionBoundary,
    log: &'a Arc<ProcessOutputLog>,
}

impl Step<'_> {
    /// Runs under the confinement of the system, or tells why that is impossible. It never runs
    /// without it instead.
    async fn confined(&self, policy: &OsSandbox) -> std::result::Result<SandboxedOutput, String> {
        let detection = detect_sandbox();
        if detection.kind == SandboxKind::None {
            return Err(format!("OS sandbox unavailable: {}", detection.reason));
        }
        let settings = self.settings();
        let policy_of_paths = self.boundary.sandbox.as_deref();
        let run = SandboxedRun {
            command: shell_command(&shell(&settings.shell), self.command),
            cwd: self.cwd.to_owned(),
            sandbox: with_scratch(policy, self.context),
            environment: session_variables(self.context, policy_of_paths, &NON_INTERACTIVE),
            timeout: self.limit,
            limits: Some(settings.limits),
            on_output: Some(self.sink()),
        };
        let ended = run_sandboxed(run, &detection, &self.context.signal).await;
        ended.map_err(|error| format!("OS sandbox failed to start: {}", error.message))
    }

    async fn open(&self) -> std::result::Result<SandboxedOutput, String> {
        let settings = self.settings();
        let policy = self.boundary.sandbox.as_deref();
        let mut environment = if policy.is_some() {
            Default::default()
        } else {
            inherited()
        };
        environment.extend(owned(session_variables(
            self.context,
            policy,
            &NON_INTERACTIVE,
        )));
        environment.insert("PWD".to_owned(), self.cwd.into());
        environment.extend(owned(scratch_variables(self.context)));
        for name in ["LIQUID", "FLECTEN"] {
            environment.insert(name.to_owned(), "1".into());
        }
        let shell = shell(&settings.shell);
        let run = CommandRun {
            command: shell_command(&shell, self.command),
            cwd: self.cwd.to_owned(),
            environment,
            timeout: self.limit,
            limits: Some(settings.limits),
            on_output: Some(self.sink()),
        };
        let done = run_command(run, &self.context.signal).await;
        let done = done.map_err(|error| format!("Cannot start {shell}: {}", error.message))?;
        let omitted = done.output.omitted();
        let kib = ((omitted + 512) / 1024).max(1);
        let marker =
            format!("\n[... {kib} KiB of middle output omitted; tail preserved below ...]\n");
        Ok(SandboxedOutput {
            exit_code: match done.end {
                CommandEnd::Aborted => Some(130),
                CommandEnd::TimedOut => Some(124),
                CommandEnd::Finished => done.exit.code,
            },
            output: done.output.text(&marker),
            truncated: omitted > 0,
            timed_out: done.end == CommandEnd::TimedOut,
            aborted: done.end == CommandEnd::Aborted,
            resource_error: done.resource_error,
            ..SandboxedOutput::default()
        })
    }

    fn settings(&self) -> fl_ports::TerminalSettings {
        let terminals = self.context.terminals.as_ref();
        terminals.map_or_else(default_terminal_settings, |terminals| terminals.settings())
    }

    fn sink(&self) -> OutputSink {
        let log = self.log.clone();
        Arc::new(move |text: String, channel: OutputChannel| {
            let log = log.clone();
            Box::pin(async move { log.write(&text, channel).await })
        })
    }
}

/// The installed shell of the settings, or its name for a message that it is missing.
fn shell(requested: &str) -> String {
    resolve_shell(requested).unwrap_or_else(|| requested.to_owned())
}
