//! The `atlas` tool in the hands of a line.

use std::sync::Arc;
use std::time::Duration;

use fl_base::{BoxFuture, Error, Result, schema};
use fl_events::ToolResult;
use fl_events::tool::Provenance;
use fl_ports::{ArgumentIssue, InputSchema, Tool, ToolContext, ToolPermission, ToolRisk, ToolSpec};
use serde_json::Value;

use super::line_tool;
use crate::line::Line;

/// Only `read`, `list` and `search`, for a background run.
pub(super) fn reading(tool: Arc<dyn Tool>) -> Result<Arc<dyn Tool>> {
    let spec = ToolSpec::parse(&schema!("tools/atlas.lines-scout.json"))?;
    Ok(line_tool(
        spec,
        Arc::new(move |args, context| match tool.refine(args) {
            Ok(args) => tool.execute(args, context),
            Err(issues) => {
                let issues: Vec<_> = issues.into_iter().map(|issue| issue.message).collect();
                let error = Error::invalid(issues.join("; "));
                Box::pin(std::future::ready(Err(error)))
            }
        }),
    ))
}

/// The whole tool. The line hears of pages it wrote in the person's own space.
pub(super) fn watched(line: Arc<Line>, inner: Arc<dyn Tool>) -> Arc<dyn Tool> {
    Arc::new(Watched { line, inner })
}

struct Watched {
    line: Arc<Line>,
    inner: Arc<dyn Tool>,
}

impl Tool for Watched {
    fn spec(&self) -> &ToolSpec {
        self.inner.spec()
    }

    fn input_schema(&self) -> InputSchema<'_> {
        self.inner.input_schema()
    }

    fn refine(&self, args: Value) -> Result<Value, Vec<ArgumentIssue>> {
        self.inner.refine(args)
    }

    fn permission(&self, args: &Value) -> ToolPermission {
        self.inner.permission(args)
    }

    fn risk(&self, args: &Value) -> Option<ToolRisk> {
        self.inner.risk(args)
    }

    fn timeout(&self, args: &Value, context: &ToolContext) -> Option<Duration> {
        self.inner.timeout(args, context)
    }

    fn provenance(&self, args: &Value) -> Option<Provenance> {
        self.inner.provenance(args)
    }

    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        let own = args["operation"] == "write" && args["space"] != "project";
        let path = args["path"].as_str().filter(|path| own && !path.is_empty());
        let path = path.map(str::to_owned);
        let (line, result) = (self.line.clone(), self.inner.execute(args, context));
        Box::pin(async move {
            let result = result.await?;
            if let Some(path) = path.filter(|_| result.ok) {
                line.memory.changed(&path, true).await?;
            }
            Ok(result)
        })
    }
}
