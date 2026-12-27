//! The `ask` tool in the hands of a line.

use std::sync::Arc;
use std::time::Duration;

use fl_base::{BoxFuture, Result};
use fl_events::ToolResult;
use fl_ports::{ArgumentIssue, InputSchema, Tool, ToolContext, ToolPermission, ToolSpec};
use serde_json::Value;

use crate::line::Line;
use crate::lock;

/// Turns of a line run one at a time, so a question of a background turn never holds it: it is
/// posted beside the turn and the answer starts one of its own.
pub(super) fn unhurried(line: Arc<Line>, inner: Arc<dyn Tool>) -> Arc<dyn Tool> {
    Arc::new(Unhurried { line, inner })
}

struct Unhurried {
    line: Arc<Line>,
    inner: Arc<dyn Tool>,
}

impl Tool for Unhurried {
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

    fn timeout(&self, args: &Value, context: &ToolContext) -> Option<Duration> {
        self.inner.timeout(args, context)
    }

    fn execute(
        &self,
        mut args: Value,
        context: ToolContext,
    ) -> BoxFuture<'static, Result<ToolResult>> {
        let background = lock(&self.line.book)
            .current()
            .is_some_and(|row| row.background);
        if background && let Value::Object(args) = &mut args {
            args.insert("background".into(), true.into());
        }
        self.inner.execute(args, context)
    }
}
