//! MCP and skills as the app wires them: setup of servers, their sign-ins and secrets, the window's
//! commands, widgets, and the extensions of a session.

mod access;
mod app_context;
mod edit;
mod extensions;
mod handlers;
mod module_servers;
mod runtime;
mod secrets;
mod service;
mod service_write;
mod session_options;
pub mod setup;
mod sign_ins;
mod view;
mod widgets;

pub use app_context::McpAppContexts;
pub use edit::{changes_sign_in_app, edit_server, server_detail};
pub use extensions::{
    AppExtensions, ExtensionSection, active_skills, create_extensions, deferred_extensions,
    discover_app_skills,
};
pub use handlers::{EXTENSION_COMMANDS, commands};
pub use runtime::{ExtensionApp, ExtensionRuntime};
pub use secrets::McpSecrets;
pub use service::{McpService, mcp_data_folder};
