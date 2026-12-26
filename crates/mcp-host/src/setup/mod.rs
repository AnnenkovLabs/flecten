//! Recognizes, finds and fills in servers before they are saved.

mod adders;
mod bundle;
mod command;
mod config_json;
mod config_toml;
mod detect;
mod draft;
mod fill;
mod found;
mod links;
mod manifest;
mod name;
mod popular;
mod registry;
mod server_json;
mod server_schema;
mod source;
mod zip;

pub use bundle::open_bundle;
pub use detect::detect_mcp;
pub use draft::{draft_id, expand_home, same_server};
pub use fill::fill_draft;
pub use found::{FoundApp, found_servers};
pub use popular::{mcp_catalog, popular_drafts};
pub use registry::parse_registry_answer;
pub use server_json::registry_drafts;
pub use source::{CommandLine, DraftContext, ShellReader, Which, installed};
