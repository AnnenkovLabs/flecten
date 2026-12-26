//! Hooks of the user (commands and HTTP endpoints run on events of a session) and the services
//! that modules replace or wrap.

mod capture;
mod command;
mod http;
mod matcher;
mod model;
mod outcome;
mod runner;
mod services;

pub use matcher::hook_matches;
pub use model::service_model_stream;
pub use runner::{DefinitionSource, HookReport, configured_hooks, create_hook_runner};
pub use services::{services, services_factory};

/// The largest request a hook is sent; the same limit holds for its answer.
pub const MAX_HOOK_REQUEST_BYTES: usize = 64 * 1024;
