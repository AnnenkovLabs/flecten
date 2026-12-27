//! Commands of `bash` that run as background jobs.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use fl_base::Result;
use fl_base::json::JsonObject;
use fl_base::time::now_ms;
use fl_events::ToolResult;
use fl_events::job::JobStatus;
use fl_exec::ProcessOutputLog;
use fl_ports::{JobFinalizer, JobOptions, TextSink, ToolContext};
use fl_tool_util::prepare_scratch;
use serde_json::json;

use super::args::BashArgs;
use crate::checkpoint::{ShellStep, begin, summary_value};
use crate::environment::{scratch_variables, session_variables, with_scratch};
use crate::support::{failed, failed_with, succeeded};

/// How a feature of the app follows a job of its own.
#[derive(Default)]
pub(super) struct Watch {
    /// Goes on after the session ends.
    pub persistent: bool,
    pub on_output: Option<TextSink>,
}

/// Starts a job and returns with its id. The checkpoint spans the whole job and is saved when it
/// ends; the session then tells the model.
pub(super) async fn start(
    args: &BashArgs,
    command: &str,
    context: &ToolContext,
    cwd: &Path,
    watch: Watch,
) -> Result<ToolResult> {
    let Some(terminals) = &context.terminals else {
        return Ok(failed("Background jobs are not available"));
    };
    let protection = context.provider_protection.as_ref();
    prepare_scratch(context.scratch_dir.as_deref())?;
    let log = ProcessOutputLog::open(
        &context.log_dir,
        &context.secrets,
        None,
        protection.map(|protection| protection.output_guard()),
    )
    .await?;
    let path = log.path().to_string_lossy().into_owned();
    let before = begin(
        context,
        &ShellStep {
            tool: "job",
            command,
            cwd,
        },
    )
    .await?;
    let boundary = context.current_boundary();
    let mut env = session_variables(context, boundary.sandbox.as_deref(), &[]);
    env.extend(scratch_variables(context));
    let options = JobOptions {
        cwd: cwd.to_owned(),
        env,
        persistent: watch.persistent,
        timeout: args
            .timeout_ms
            .map(|limit| Some(Duration::from_millis(limit))),
        sandbox: boundary
            .os_sandbox
            .map(|policy| Arc::new(with_scratch(&policy, context))),
        output_guard: protection.map(|protection| protection.output_guard()),
        protect: protection.map(|protection| {
            let vault = protection.vault().clone();
            Arc::new(move |text: &str| vault.protect_text(text)) as _
        }),
        on_output: watch.on_output,
        full_output: Some(Arc::new(log)),
    };
    let finalize: JobFinalizer = Box::new(|_| {
        Box::pin(async move {
            let summary = before?.finish().await;
            Some(JsonObject::from_iter([(
                "checkpoint".to_owned(),
                summary_value(&summary),
            )]))
        })
    });
    let job = terminals.start_job(command, options, Some(finalize));
    let view = job.snapshot().view(now_ms());
    let data = json!({ "kind": "job", "job": view });
    if view.status == JobStatus::Failed {
        terminals.settled_job(&view.id).await;
        let error = view
            .error
            .unwrap_or_else(|| "Job failed to start".to_owned());
        return Ok(failed_with(error, data));
    }
    let id = &view.id;
    let pid = view
        .pid
        .map_or_else(|| "?".to_owned(), |pid| pid.to_string());
    let output = format!(
        "Started background job {id} (pid {pid}).\nYou will be notified when it exits. Use bash with op=\"read\", op=\"wait\", or op=\"stop\" and id=\"{id}\"; do not poll with sleep.\nIts whole output goes to {path}."
    );
    Ok(ToolResult {
        full_output_path: Some(path),
        ..succeeded(output, data)
    })
}
