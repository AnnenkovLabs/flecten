//! Keeps secrets from a model provider: it sees tags, and only tool calls get the secrets back.

mod events;
mod formats;
mod output;
mod request;
mod scanner;
mod vault;

use std::sync::Arc;

use fl_base::json::JsonObject;
use fl_base::redact::is_sensitive_key;
use fl_base::{Error, Result, prompt};
use fl_events::provider::ModelRequest;
use fl_ports::{ModelStream, OutputGuard, ProviderProtection, SecretVault};
use serde_json::Value;

pub use vault::Vault;

/// Tools that only hand text on to another model, a person or the memory.
const REFERENCE_TOOLS: [&str; 8] = [
    "task",
    "worker",
    "memory",
    "context",
    "todo",
    "ask",
    "ask_talker",
    "done",
];
/// Tools that take every argument as data.
const DATA_TOOLS: [&str; 8] = [
    "edit",
    "write",
    "apply_patch",
    "notebook_edit",
    "read",
    "media_read",
    "glob",
    "grep",
];

/// Protection of one provider.
pub struct Protection {
    vault: Arc<Vault>,
    shared: Arc<dyn SecretVault>,
}

impl Protection {
    /// Knows the secrets of `configuration` and of the environment from the start.
    pub fn new(configuration: &Value) -> Self {
        let vault = Arc::new(Vault::new());
        vault.learn_value(configuration);
        let variables = std::env::vars_os().filter_map(|(name, value)| {
            let name = name
                .into_string()
                .ok()
                .filter(|name| is_sensitive_key(name))?;
            Some((name, Value::String(value.to_string_lossy().into_owned())))
        });
        vault.learn_value(&Value::Object(variables.collect::<JsonObject>()));
        Self {
            shared: vault.clone(),
            vault,
        }
    }
}

impl ProviderProtection for Protection {
    fn vault(&self) -> &Arc<dyn SecretVault> {
        &self.shared
    }

    fn request(&self, mut request: ModelRequest) -> ModelRequest {
        request.system.push_str("\n\n");
        request.system.push_str(&prompt!("provider-protection.md"));
        request::protect(&self.vault, request)
    }

    fn output_guard(&self) -> Box<dyn OutputGuard> {
        Box::new(output::Buffer::new(self.vault.clone()))
    }

    fn events(&self, stream: ModelStream, request: &ModelRequest) -> ModelStream {
        events::inspect(self.vault.clone(), stream, request)
    }

    fn restore_arguments(&self, tool: &str, args: Value) -> Value {
        self.try_restore_arguments(tool, args.clone())
            .unwrap_or(args)
    }

    fn try_restore_arguments(&self, tool: &str, args: Value) -> Result<Value> {
        if REFERENCE_TOOLS.contains(&tool) {
            return self.vault.reveal(args, &|_, tag| Ok(tag.to_owned()));
        }
        if DATA_TOOLS.contains(&tool) {
            return self.vault.try_restore(args);
        }
        // shortcut: only secrets that are safe inside a shell word go to programs and outside;
        // others need a way to pass arguments that no shell reads.
        self.vault.reveal(args, &|secret, _| {
            let is_safe = |char: char| char.is_ascii_alphanumeric() || "_-./:@%+=,".contains(char);
            if secret.chars().all(is_safe) {
                return Ok(secret.to_owned());
            }
            Err(Error::invalid(
                "Provider protection cannot restore this secret into an executable or external tool argument. Use an env/file or an encoded representation instead.",
            ))
        })
    }
}
