use std::path::Path;
use std::sync::Arc;

use fl_base::{Abort, BoxFuture};
use fl_events::ToolResult;
use fl_ports::testing::tool_limits;
use fl_ports::{PostWriteNotes, Tool, ToolContext, WrittenFile};
use fl_tool_util::ReadTracker;
use serde_json::{Value, json};

pub struct Quiet;

impl PostWriteNotes for Quiet {
    fn post_write_notes(
        &self,
        _: Vec<WrittenFile>,
        _: ToolContext,
        _: bool,
    ) -> BoxFuture<'static, String> {
        Box::pin(async { String::new() })
    }
}

pub fn context(cwd: &Path) -> ToolContext {
    ToolContext::new(
        "s_test",
        cwd,
        &cwd.join(".flecten/logs"),
        tool_limits(),
        Arc::new(ReadTracker::new()),
        Abort::new(),
    )
}

/// Writes a file and tells the context that the model has read it.
pub fn seen(context: &ToolContext, name: &str, bytes: impl AsRef<[u8]>) {
    let path = context.cwd.join(name);
    std::fs::write(&path, bytes.as_ref()).expect("a file");
    let text = fl_tool_util::decode_file_bytes(bytes.as_ref()).text;
    context.reads.record(&path.to_string_lossy(), &text);
}

pub fn text(context: &ToolContext, name: &str) -> String {
    std::fs::read_to_string(context.cwd.join(name)).expect("a file")
}

pub async fn run(tool: Arc<dyn Tool>, args: Value, context: &ToolContext) -> ToolResult {
    tool.execute(args, context.clone())
        .await
        .expect("the tool ran")
}

pub async fn edit(context: &ToolContext, args: Value) -> ToolResult {
    run(fl_tools_edit::edit_tool(Arc::new(Quiet)), args, context).await
}

pub async fn patch(context: &ToolContext, sections: &str) -> ToolResult {
    let patch = format!("*** Begin Patch\n{sections}\n*** End Patch");
    let tool = fl_tools_edit::apply_patch_tool(Arc::new(Quiet));
    run(tool, json!({ "patch": patch }), context).await
}
