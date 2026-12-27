//! One prepared call: attempts, the deadline of each, the log and the excerpt.

use std::sync::Arc;
use std::time::{Duration, Instant};

use fl_base::task::begun;
use fl_base::{Error, Result};
use fl_events::{ToolResult, Validate};
use fl_ports::{
    Deadline, HarnessService, PreparedCall, ServiceCall, ServiceLive, ServiceNext, ServiceReply,
    ToolContext, ToolLimits, ToolServiceInput,
};
use serde_json::{Value, json};

use crate::logs::{LogInput, write_tool_log};
use crate::retry;
use crate::util::fail;

const GRACE: Duration = Duration::from_secs(30);

pub(crate) async fn run(
    prepared: PreparedCall,
    mut context: ToolContext,
    limits: ToolLimits,
) -> ToolResult {
    let PreparedCall {
        call,
        tool,
        repaired,
    } = prepared;
    context.native_video = call.name == "media_read"
        && call
            .extra_content
            .as_ref()
            .is_some_and(|v| v.get("origin").and_then(Value::as_str) == Some("video_read"));
    context.call_id = Some(call.id.as_str().into());
    let started = Instant::now();
    let max_attempts = if tool.spec().mutating {
        1
    } else {
        retry::ATTEMPTS
    };
    let mut attempt = 1;
    let mut result = loop {
        let mut result = once(&tool, call.args.clone(), context.clone(), limits).await;
        if let Some(protection) = &context.provider_protection {
            result = protection.vault().protect_result(result);
        }
        if result.ok || attempt == max_attempts {
            break result;
        }
        if context.signal.is_aborted() {
            break retry::aborted(result.output);
        }
        if retry::result_failure_kind(&result) != Some(fl_ports::ToolFailureKind::Transient) {
            break result;
        }
        let delay = retry::tool_retry_delay(attempt, retry::random());
        let delay = delay.max(retry::asked_delay(&result));
        if context.signal.sleep(delay).await.is_err() {
            break retry::aborted(result.output);
        }
        attempt += 1;
    };
    if context.signal.is_aborted() && !result.ok {
        result = retry::aborted(result.output);
    }

    let duration = (started.elapsed().as_secs_f64() * 1000.0).round();
    let name = tool.spec().name.as_str();
    let log = write_tool_log(LogInput {
        tool: name,
        call_id: &call.id,
        text: &result.output,
        log_dir: &context.log_dir,
        limits,
        existing: result.full_output_path.as_deref(),
        secrets: &context.secrets,
    })
    .await;
    let cut = result.data.as_ref().is_some_and(|data| {
        let is_on = |key| data.get(key) == Some(&Value::Bool(true));
        is_on("truncated") || is_on("folded")
    });
    let pointer = match &log.path {
        Some(path) => (log.truncated || cut).then(|| format!("[full output: {path}]")),
        // The call has run: its result stands even when the log could not be written.
        None => log
            .truncated
            .then(|| "[the full output could not be saved]".to_owned()),
    };
    let trailer: Vec<String> = result
        .trailer
        .take()
        .into_iter()
        .chain(pointer)
        .filter(|line| !line.is_empty())
        .collect();
    if log.excerpt != result.output
        && matches!(name, "memory" | "done" | "module")
        && let Some(Value::Object(data)) = &mut result.data
    {
        data.shift_remove("memoryReferences");
        data.shift_remove("moduleReferences");
    }
    result.provenance = result.provenance.or_else(|| tool.provenance(&call.args));
    result.output = log.excerpt;
    result.trailer = Some(trailer.join("\n"));
    result.full_output_path = log.path;
    result.duration_ms = Some(duration);
    if attempt > 1 {
        result.attempts = Some(attempt as u64);
    }
    if repaired {
        result.repaired = Some(true);
    }
    result
}

async fn once(
    tool: &Arc<dyn fl_ports::Tool>,
    args: Value,
    context: ToolContext,
    limits: ToolLimits,
) -> ToolResult {
    let budget = tool
        .timeout(&args, &context)
        .filter(|budget| !budget.is_zero())
        .unwrap_or_else(|| limits.bash_timeout.saturating_add(GRACE));
    let parent = context.signal.clone();
    let signal = parent.child();
    let deadline = Deadline::new(budget);
    let scoped = deadline.scope(context, signal.clone());
    // A timed out mutation may still finish in the background; tools that matter watch the signal.
    let mut execution = begun("tool", execute(Arc::clone(tool), args, scoped));
    // Dropping this future stops the tool as well.
    let guard = CancelOnDrop(Some(signal.clone()));
    let finished = tokio::select! {
        biased;
        // A tool that ends because of the stop may answer as if it had finished its work.
        _ = signal.cancelled() => None,
        finished = &mut execution => Some(finished),
        () = deadline.expired() => {
            signal.abort(Error::timeout(budget));
            None
        }
    };
    guard.disarm();
    match finished {
        Some(Ok(result)) => result,
        Some(Err(error)) => retry::thrown(&error),
        None => {
            let (message, kind) = if parent.is_aborted() {
                ("Tool aborted".to_owned(), "aborted")
            } else {
                let seconds = (budget.as_secs_f64()).round();
                (format!("Tool timed out after {seconds}s"), "timeout")
            };
            ToolResult {
                data: Some(json!({ "errorKind": kind })),
                ..fail(message)
            }
        }
    }
}

struct CancelOnDrop(Option<fl_base::Abort>);

impl CancelOnDrop {
    fn disarm(mut self) {
        self.0 = None;
    }
}

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        if let Some(signal) = &self.0 {
            signal.cancel();
        }
    }
}

/// Runs the tool, through the modules that wrap tools where there are any.
fn execute(
    tool: Arc<dyn fl_ports::Tool>,
    args: Value,
    context: ToolContext,
) -> fl_base::BoxFuture<'static, Result<ToolResult>> {
    Box::pin(async move {
        let services = context
            .services
            .clone()
            .filter(|services| services.has(HarnessService::Tool.as_str()));
        let Some(services) = services else {
            return tool.execute(args, context).await;
        };
        let input = serde_json::to_value(ToolServiceInput {
            tool: tool.spec().name.clone(),
            input: args,
            session_id: context.session_id.to_string(),
            call_id: context.call_id.as_deref().map(str::to_owned),
            cwd: context.cwd.to_string_lossy().into_owned(),
        })?;
        let signal = context.signal.clone();
        let outer = context.clone();
        let builtin: ServiceNext = Arc::new(move |call: ServiceCall| {
            let tool = Arc::clone(&tool);
            let mut context = call.live.context.unwrap_or_else(|| outer.clone());
            context.signal = call.signal;
            Box::pin(async move {
                let input: ToolServiceInput = fl_base::json::read(call.input)?;
                let result = tool.execute(input.input, context).await?;
                Ok(ServiceReply::Value(serde_json::to_value(result)?))
            })
        });
        let live = ServiceLive {
            context: Some(context),
            ..ServiceLive::default()
        };
        let call = ServiceCall::new(HarnessService::Tool, input, signal, live);
        let value = services.invoke(call, Some(builtin)).await?.into_value()?;
        let mut result: ToolResult = fl_base::json::from_value(value)?;
        result
            .validate("")
            .map_err(|issue| Error::invalid(format!("Invalid tool result: {issue}")))?;
        Ok(result)
    })
}
