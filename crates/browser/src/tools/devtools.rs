//! The tools of devtools mode: the helper finds out, the core limits the time and saves files.

use std::sync::Arc;
use std::time::Duration;

use fl_base::fs::write_atomic;
use fl_base::{BoxFuture, Result};
use fl_events::ToolResult;
use fl_ports::ToolContext;
use fl_tool_util::mutation_path;
use serde_json::{Value, json};

use super::Parts;
use super::result::{download_folder, failed, web};
use crate::reply::DevtoolsReply;
use crate::service::CallOptions;

type Outcome = BoxFuture<'static, Result<ToolResult>>;

/// How long a tool may take on the page.
pub(super) fn limit(tool: &str) -> Duration {
    Duration::from_secs(match tool {
        "browser_performance" => 90,
        "browser_memory" => 120,
        "browser_audit" => 60,
        _ => 30,
    })
}

async fn call(
    tool: &str,
    parts: &Parts,
    args: Value,
    context: &ToolContext,
) -> std::result::Result<DevtoolsReply, String> {
    let options = CallOptions {
        folder: download_folder(context)
            .await
            .map_err(|error| error.message)?,
        ..CallOptions::default()
    };
    let name = format!("browser_{tool}");
    let time = limit(&name);
    let signal = context.signal.with_timeout(time);
    let done = parts
        .service
        .devtools(&context.session_id, tool, args, &signal, options);
    done.await.map_err(|error| {
        if context.signal.is_aborted() {
            "Cancelled.".to_owned()
        } else if signal.is_aborted() {
            let seconds = time.as_secs();
            format!(
                "{name} did not finish in {seconds}s. A dialog may be open on the page: answer it with the dialog step of browser_act, or reload with browser_go."
            )
        } else {
            error.message
        }
    })
}

/// Runs a tool whose answer is text.
pub(super) fn run(
    tool: &'static str,
    parts: Arc<Parts>,
    args: Value,
    context: ToolContext,
) -> Outcome {
    Box::pin(async move {
        Ok(match call(tool, &parts, args, &context).await {
            Ok(reply) => ToolResult {
                provenance: Some(web(&reply.url)),
                ..ToolResult::ok(reply.text)
            },
            Err(error) => failed(error),
        })
    })
}

pub(super) fn network(parts: Arc<Parts>, mut args: Value, context: ToolContext) -> Outcome {
    let save_to = args.as_object_mut();
    let save_to = save_to.and_then(|args| args.shift_remove("saveTo"));
    let Some(Value::String(save_to)) = save_to else {
        return run("network", parts, args, context);
    };
    Box::pin(async move {
        args["body"] = true.into();
        let reply = match call("network", &parts, args, &context).await {
            Ok(reply) => reply,
            Err(error) => return Ok(failed(error)),
        };
        let body = reply.body.unwrap_or_default();
        let result = save(&parts, body, &save_to, context).await?;
        Ok(ToolResult {
            provenance: Some(web(&reply.url)),
            ..result
        })
    })
}

fn size(bytes: usize) -> String {
    #[allow(clippy::cast_precision_loss, reason = "the size of a response fits")]
    let count = bytes as f64;
    match bytes {
        0..1_000 => format!("{bytes}B"),
        1_000..1_000_000 => format!("{:.1}kB", count / 1e3),
        _ => format!("{:.1}MB", count / 1e6),
    }
}

/// Saves the body of a response under the same checks as the `write` tool.
async fn save(
    parts: &Parts,
    body: Vec<u8>,
    save_to: &str,
    context: ToolContext,
) -> Result<ToolResult> {
    let body = match String::from_utf8(body) {
        Ok(text) => {
            let args = json!({ "path": save_to, "content": text });
            return parts.write.execute(args, context).await;
        }
        Err(binary) => binary.into_bytes(),
    };
    let external = &context.authorized_external_paths;
    let path = mutation_path(&context.cwd, save_to, None, external)?;
    if let Some(sandbox) = context.current_boundary().sandbox {
        let decision = sandbox.check_write(&path).await;
        if !decision.allowed {
            return Ok(failed(decision.reason));
        }
    }
    if path.exists() {
        return Ok(failed(format!(
            "{save_to} exists. Choose another file name."
        )));
    }
    let written = size(body.len());
    write_atomic(&path, body, None, &context.signal).await?;
    Ok(ToolResult::ok(format!(
        "Wrote {save_to} ({written}, binary)."
    )))
}
