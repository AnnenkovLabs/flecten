//! The `notebook_edit` tool.

mod cells;
mod run;

use std::sync::Arc;

use fl_base::{BoxFuture, Result};
use fl_events::ToolResult;
use fl_events::approval::PermissionAction;
use fl_ports::{Tool, ToolContext, ToolPermission, ToolSpec};
use serde_json::Value;

pub use cells::{NotebookChange, NotebookEdit, change_notebook};

use crate::support::{arguments, spec};

struct Edit(ToolSpec);

impl Tool for Edit {
    fn spec(&self) -> &ToolSpec {
        &self.0
    }

    fn permission(&self, _args: &Value) -> ToolPermission {
        ToolPermission::Action(PermissionAction::Write)
    }

    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        Box::pin(async move { run::run(arguments(args)?, context).await })
    }
}

/// Changes one cell of a Jupyter notebook.
pub fn notebook_edit_tool() -> Arc<dyn Tool> {
    Arc::new(Edit(spec(&fl_base::schema!("tools/notebook_edit.json"))))
}
