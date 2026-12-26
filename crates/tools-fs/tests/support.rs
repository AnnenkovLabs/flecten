use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use fl_base::{Abort, BoxFuture};
use fl_events::ToolResult;
use fl_ports::{PostWriteNotes, Tool, ToolContext, ToolLimits, WrittenFile};
use fl_tool_util::ReadTracker;
use serde_json::Value;

pub fn context(cwd: &Path) -> ToolContext {
    let limits = ToolLimits {
        max_output_bytes: 50_000,
        max_output_lines: 2000,
        bash_timeout: Duration::from_secs(10),
        read_limit_lines: 2000,
    };
    ToolContext::new(
        "s_test",
        cwd,
        &cwd.join(".flecten/logs"),
        limits,
        Arc::new(ReadTracker::new()),
        Abort::new(),
    )
}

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

pub async fn run(tool: &Arc<dyn Tool>, args: Value, context: &ToolContext) -> ToolResult {
    tool.execute(args, context.clone())
        .await
        .expect("the tool ran")
}

pub fn put(root: &Path, name: &str, content: &str) {
    let path = root.join(name);
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("folders");
    std::fs::write(path, content).expect("a file");
}
