//! The shape of the settings file. Field order is the order of the saved file.

mod features;
mod mcp;
mod model;
mod policy;
mod provider;
mod root;
mod runtime;

pub use features::*;
pub use mcp::*;
pub use model::*;
pub use policy::*;
pub use provider::*;
pub use root::*;
pub use runtime::*;

/// The version that `save_config` writes.
pub const CONFIG_SCHEMA_VERSION: u64 = 4;
