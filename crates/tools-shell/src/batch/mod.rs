//! The `batch_exec` tool: a script of the model that calls other tools and works on what they give.

mod exchange;
mod output;
mod rpc;
mod run;
mod runner;
mod scratch;
mod spawn;

use std::sync::Arc;
use std::time::Duration;

use fl_base::{BoxFuture, Result};
use fl_events::ToolResult;
use fl_events::tool::Provenance;
use fl_ports::{Tool, ToolContext, ToolSpec};
use serde::Deserialize;
use serde_json::Value;

use crate::bash::bash_tool;
use crate::support::{ANSWER_GRACE, arguments, milliseconds, shell_provenance, spec};

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BatchArgs {
    code: String,
    timeout_ms: Option<u64>,
}

/// Runs scripts. A script calls the tools of its session; `fallback` has `read`, `grep`, `glob`,
/// `edit`, `write`, `apply_patch` and `lsp` for a session that does not show them to its model.
pub fn batch_exec_tool(mut fallback: Vec<Arc<dyn Tool>>) -> Arc<dyn Tool> {
    fallback.push(bash_tool());
    Arc::new(BatchExec {
        spec: spec(&fl_base::schema!("tools/batch_exec.json")),
        fallback: fallback.into(),
    })
}

struct BatchExec {
    spec: ToolSpec,
    fallback: Arc<[Arc<dyn Tool>]>,
}

impl Tool for BatchExec {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn timeout(&self, args: &Value, _context: &ToolContext) -> Option<Duration> {
        Some(milliseconds(args, "timeoutMs").unwrap_or(DEFAULT_TIMEOUT) + ANSWER_GRACE)
    }

    fn provenance(&self, _args: &Value) -> Option<Provenance> {
        Some(shell_provenance("batch_exec".to_owned()))
    }

    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        let fallback = self.fallback.clone();
        Box::pin(async move {
            let args: BatchArgs = arguments(args)?;
            let limit = args
                .timeout_ms
                .map_or(DEFAULT_TIMEOUT, Duration::from_millis);
            run::run(&args.code, limit, &context, &fallback).await
        })
    }
}
