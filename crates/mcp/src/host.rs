//! What the servers of modules need from the program around them.

use fl_ports::Subscription;

use crate::session::{McpSessionOptions, McpSessionRuntime};

/// Connects the servers of modules to the questions, sign-ins and views of the saved servers.
pub trait ModuleMcpHost: Send + Sync {
    /// How a module starts its servers.
    fn options(&self) -> McpSessionOptions;

    /// Shows the servers of a module until the handle is dropped.
    fn register_runtime(&self, runtime: McpSessionRuntime, module: &str) -> Subscription;
}
