//! Client of the Model Context Protocol: connects servers, keeps them healthy and gives their
//! tools, resources, prompts and widgets to the model and the window.

mod app_copies;
mod app_meta;
mod app_resource;
mod caller;
mod catalog;
mod catalog_tools;
mod client;
mod connect;
mod connection;
mod context;
mod definition;
mod elicitation;
mod exposure;
mod health;
mod host;
mod icon;
mod media;
mod oauth;
mod problem;
mod prompt;
mod question;
mod result;
mod schema;
mod session;
mod tool;
mod transport;
mod view;
mod visible;
mod web;

pub use app_copies::{read_app_copy, remove_app_copies, save_app_copy};
pub use app_meta::{McpToolAppMeta, mcp_app_meta};
pub use app_resource::{call_mcp_app_tool, read_mcp_app, read_mcp_resource};
pub use catalog::{
    McpPrompt, McpPromptArgument, McpResource, McpResourceTemplate, McpServerCatalogs,
};
pub use connection::{LoadedTool, McpConnection, parse_session_config};
pub use context::{McpContextKind, McpContextResult};
pub use definition::{McpServerInfo, McpToolAnnotations, McpToolDefinition};
pub use elicitation::{McpElicitationBroker, OnElicitations};
pub use exposure::tool_excluded;
pub use host::ModuleMcpHost;
pub use icon::{McpIconSource, mcp_saved_icon, mcp_site_icon};
pub use oauth::{
    MCP_REDIRECT, McpAuthorization, McpAuthorizationState, McpChallenge, McpOAuthClient,
    McpSecureStore, OnSignIn, TokenProvider,
};
pub use problem::{MCP_FAILED, invalid_config_problem, mcp_problem};
pub use prompt::{McpInstructions, fit_mcp_instructions, render_mcp_instructions};
pub use question::{
    McpElicitationAction, McpElicitationMode, McpElicitationRequest, McpElicitationResponse,
};
pub use session::{
    McpRuntimeLog, McpServers, McpSessionOptions, McpSessionRuntime, TokenProviders,
    connect_mcp_servers,
};
pub use view::{McpSignIn, McpViewInput, is_tool_rule, mcp_server_views, mcp_target, rule_access};
