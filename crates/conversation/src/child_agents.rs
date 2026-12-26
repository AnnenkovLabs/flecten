//! Child agents of a project, and the types of subagents that start them.

use std::path::PathBuf;
use std::sync::Arc;

use fl_agent_services::{
    ChildRuntime, ConfigSource, app_subagents, subagent_child_runner, subagent_tool_catalog,
};
use fl_base::Result;
use fl_delegation::subagents::SubagentRuntime;
use fl_ports::{SubagentChildRunner, ToolRegistry};

/// Starts child sessions for the `task` tool and for reviews.
pub struct ChildAgents {
    run: SubagentChildRunner,
    cwd: PathBuf,
    config: ConfigSource,
    tools: Arc<dyn Fn() -> Arc<dyn ToolRegistry> + Send + Sync>,
    trusted: Arc<dyn Fn() -> bool + Send + Sync>,
    /// The folder has instructions and settings of its own.
    has_project: bool,
}

/// The types of subagents in force.
pub struct Subagents {
    pub runtime: SubagentRuntime,
    /// The tools of the project; `task` lists the types.
    pub tools: Arc<dyn ToolRegistry>,
}

impl ChildAgents {
    pub fn new(runtime: ChildRuntime) -> Self {
        Self {
            cwd: runtime.cwd.clone(),
            config: runtime.config.clone(),
            tools: runtime.tools.clone(),
            trusted: runtime.trusted.clone(),
            has_project: runtime.project_root != Some(None),
            run: subagent_child_runner(runtime),
        }
    }

    /// Runs one child session, as a review does.
    pub fn runner(&self) -> SubagentChildRunner {
        self.run.clone()
    }

    /// Reads the definitions of subagents again, which a change of the tools asks for. Blocks for
    /// the files.
    pub fn subagents(&self) -> Result<Subagents> {
        let tools = (self.tools)();
        let config = (self.config)();
        let dirs: Vec<PathBuf> = config.subagents.dirs.iter().map(PathBuf::from).collect();
        let runtime = app_subagents(
            &self.cwd,
            (self.trusted)() && self.has_project,
            tools.clone(),
            self.run.clone(),
            &dirs,
        )?;
        let tools = subagent_tool_catalog(tools, &runtime);
        Ok(Subagents { runtime, tools })
    }
}
