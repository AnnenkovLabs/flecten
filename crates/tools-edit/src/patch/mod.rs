//! The `apply_patch` tool: several files changed in one transaction.

mod commit;
mod hunks;
mod plan;
mod run;

use std::sync::Arc;

use fl_base::{BoxFuture, Result};
use fl_events::ToolResult;
use fl_ports::{PostWriteNotes, Tool, ToolContext, ToolSpec};
use serde::Deserialize;
use serde_json::Value;

use crate::support::spec;

pub use fl_text::{Hunk, HunkLine, HunkLineKind, PatchFile, PatchOp, parse_apply_patch};
pub use hunks::apply_hunks;

#[derive(Deserialize)]
struct PatchArgs {
    patch: String,
    #[serde(default)]
    why: Option<String>,
}

struct ApplyPatch {
    spec: ToolSpec,
    notes: Arc<dyn PostWriteNotes>,
}

impl Tool for ApplyPatch {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        let notes = self.notes.clone();
        Box::pin(async move {
            let args: PatchArgs = fl_base::json::read(args)?;
            run::run(args, context, notes).await
        })
    }
}

/// Adds, changes, moves and deletes files from one Codex-style patch; `notes` adds what broke.
pub fn apply_patch_tool(notes: Arc<dyn PostWriteNotes>) -> Arc<dyn Tool> {
    Arc::new(ApplyPatch {
        spec: spec(&fl_base::schema!("tools/apply_patch.json")),
        notes,
    })
}
