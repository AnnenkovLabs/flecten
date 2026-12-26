//! The subagents of a workspace and the list of them the `task` tool shows.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use fl_base::Result;
use fl_base::json::stringify;
use fl_base::paths::home_dir;
use fl_delegation::subagents::{
    CreateSubagentRuntimeOptions, SubagentRuntime, create_subagent_runtime,
};
use fl_ports::{SubagentChildRunner, Tool, ToolRegistry, with_spec};
use serde_json::json;

const MARKER: &str = "\n\nAvailable subagents:\n";

/// The subagents with the definitions of the user and, in a trusted project, of the project.
/// Blocks for the files.
pub fn app_subagents(
    cwd: &Path,
    trusted: bool,
    tools: Arc<dyn ToolRegistry>,
    run_child: SubagentChildRunner,
    extra: &[PathBuf],
) -> Result<SubagentRuntime> {
    let mut directories = extra.to_vec();
    directories.push(home_dir().join(".flecten").join("agents"));
    if trusted {
        directories.push(cwd.join(".flecten").join("agents"));
    }
    create_subagent_runtime(CreateSubagentRuntimeOptions {
        specs: None,
        definitions: Vec::new(),
        directories,
        run_child,
        tools: Some(tools),
    })
}

/// The registry with the current roles in the description of `task`.
pub fn subagent_tool_catalog(
    tools: Arc<dyn ToolRegistry>,
    runtime: &SubagentRuntime,
) -> Arc<dyn ToolRegistry> {
    let text = |value: &str| stringify(&json!(value));
    let roles: Vec<String> = runtime
        .registry
        .list()
        .iter()
        .map(|spec| {
            let mut role = format!(
                "- {{\"id\": {}, \"description\": {}",
                text(&spec.id),
                text(&spec.description)
            );
            if !spec.allowed_tools.is_empty() {
                role.push_str(&format!(
                    ", \"allowedTools\": {}",
                    stringify(&json!(spec.allowed_tools))
                ));
            }
            if spec.isolated {
                role.push_str(", \"isolation\": \"worktree\"");
            }
            role.push('}');
            role
        })
        .collect();
    let roles = roles.join("\n");
    tools.reshape(&|tool: &Arc<dyn Tool>| {
        let spec = tool.spec();
        if spec.name != "task" {
            return None;
        }
        let mut spec = spec.clone();
        let own = spec
            .description
            .find(MARKER)
            .unwrap_or(spec.description.len());
        spec.description.truncate(own);
        spec.description = format!("{}{MARKER}{roles}", spec.description);
        Some(with_spec(tool.clone(), spec))
    })
}
