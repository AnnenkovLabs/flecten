//! What the daemon takes from the parts of the app that it does not assemble itself.

use std::path::Path;
use std::sync::Arc;

use fl_base::{BoxFuture, Result};
use fl_config::HarnessConfig;
use fl_ports::ModelProvider;
use fl_provider_runtime::{ChatGptEndpoints, chatgpt_pool};

pub use fl_lines::{Approval, line_templates};
pub use fl_lines_github::{HOOK, valid_signature};

/// The provider of the settings; its requests never carry a known secret.
pub fn model_provider(config: &HarnessConfig) -> Result<Arc<dyn ModelProvider>> {
    let registry = crate::service::provider_registry();
    Ok(registry.create_provider(config, None)?.provider)
}

/// Reads the ChatGPT accounts of a profile into this process.
pub fn open_chatgpt(profile: &Path) -> BoxFuture<'static, ()> {
    chatgpt_pool().open(profile, ChatGptEndpoints::default())
}

/// Whether a ChatGPT account is signed in.
pub fn chatgpt_signed_in() -> bool {
    chatgpt_pool().signed_in()
}
