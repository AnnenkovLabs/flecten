//! The MCP servers that a module brings.

use std::path::Path;
use std::sync::Arc;

use fl_base::{BoxFuture, Result};
use fl_config::McpServerConfig;
use fl_events::mcp_status::McpServerStatus;

use crate::Tool;

/// What a server says about its use, for the text of its module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerInstructions {
    pub server: String,
    pub text: String,
}

/// Starts the servers of modules: with the questions, the sign-in and the registry of the others.
pub trait ModuleServersPort: Send + Sync {
    /// Connects `servers` by id and answers once each of them is ready or failed. `module` names
    /// the owner in questions to the user and in the list of servers.
    fn connect(
        &self,
        servers: Vec<(String, McpServerConfig)>,
        cwd: &Path,
        module: &str,
    ) -> BoxFuture<'static, Result<Arc<dyn ModuleServers>>>;
}

/// Running servers of one module.
pub trait ModuleServers: Send + Sync {
    fn tools(&self) -> Vec<Arc<dyn Tool>>;

    fn statuses(&self) -> Vec<McpServerStatus>;

    fn instructions(&self) -> Vec<ServerInstructions>;

    /// Ends the servers and their place in the registry.
    fn close(&self) -> BoxFuture<'static, ()>;
}
