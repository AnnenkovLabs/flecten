//! Runs the tools of a learning request, which has no session around it.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use fl_base::{Abort, utf16};
use fl_events::provider::ToolSchema;
use fl_events::{ToolCall, ToolResult};
use fl_ports::{ReadTracker, ToolContext, ToolLimits, ToolRegistry};
use fl_proto_services::twin::{TwinTraceKind, TwinTraceStatus};
use fl_tools_session::{Registry, RegistryOptions};

use crate::answer::cleaned;
use crate::tools::TwinToolSet;
use crate::trace::{Trace, step};
use crate::workspace::TwinWorkspace;

const LIMITS: ToolLimits = ToolLimits {
    max_output_bytes: 32_000,
    max_output_lines: 600,
    bash_timeout: Duration::from_secs(60),
    read_limit_lines: 400,
};

/// What a tool call is about, for the window.
fn subject(call: &ToolCall) -> Option<&str> {
    let text = |key: &str| call.args.get(key).filter(|value| !value.is_null());
    let value = match call.name.as_str() {
        "bash" => text("command"),
        _ => text("pattern").or_else(|| text("path")),
    };
    value?.as_str().filter(|text| !text.is_empty())
}

/// The tools of one import.
pub(crate) struct Toolkit {
    registry: Arc<Registry>,
    cwd: PathBuf,
    logs: PathBuf,
    reads: Arc<dyn ReadTracker>,
    secrets: Vec<String>,
}

impl Toolkit {
    pub fn new(
        tools: &TwinToolSet,
        workspace: &TwinWorkspace,
        reads: Arc<dyn ReadTracker>,
        secrets: Vec<String>,
    ) -> Self {
        Self {
            registry: Registry::new(tools.confined(workspace), RegistryOptions::new(LIMITS)),
            cwd: workspace.cwd.clone(),
            logs: workspace.desk.join("logs"),
            reads,
            secrets,
        }
    }

    pub fn specs(&self) -> Vec<ToolSchema> {
        self.registry.specs()
    }

    /// Runs a call and shows it. Its output reaches the model without credentials.
    pub async fn run(&self, call: &ToolCall, trace: &Trace, signal: &Abort) -> ToolResult {
        let detail = subject(call).map(|text| cleaned(text, &self.secrets));
        let detail = detail.map(|text| utf16::head(&text, 300).to_owned());
        let show = |status| {
            let kind = TwinTraceKind::Tool;
            trace(step(kind, &call.id, &call.name, detail.clone(), status));
        };
        show(TwinTraceStatus::Running);
        let result = self.execute(call, signal).await;
        show(match result.ok {
            true => TwinTraceStatus::Done,
            false => TwinTraceStatus::Error,
        });
        ToolResult {
            output: cleaned(&result.output, &self.secrets),
            ..result
        }
    }

    async fn execute(&self, call: &ToolCall, signal: &Abort) -> ToolResult {
        let prepared = match self.registry.prepare(call) {
            Ok(prepared) => prepared,
            Err(refused) => return *refused,
        };
        let reads = self.reads.clone();
        let mut context =
            ToolContext::new("twin", &self.cwd, &self.logs, LIMITS, reads, signal.clone());
        context.secrets = Arc::new(self.secrets.clone());
        self.registry.run(prepared, context).await
    }
}
