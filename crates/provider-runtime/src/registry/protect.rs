//! Tags in place of the secrets that settings add to a request body.

use std::sync::Arc;

use fl_base::json::JsonObject;
use fl_config::{ProviderConfig, StructuredOutput};
use fl_ports::SecretVault;
use serde_json::Value;

fn object(vault: &Arc<dyn SecretVault>, value: &mut JsonObject) {
    match vault.protect(Value::Object(std::mem::take(value))) {
        Value::Object(protected) => *value = protected,
        // A vault keeps the shape of a value; nothing unprotected is left behind if not.
        _ => value.clear(),
    }
}

/// The settings of a provider with every free-form body protected.
pub(super) fn protect_config(
    mut definition: ProviderConfig,
    vault: &Arc<dyn SecretVault>,
) -> ProviderConfig {
    if let Some(body) = &mut definition.extra_body {
        object(vault, body);
    }
    if let Some(key) = definition.prompt_cache_key.take() {
        definition.prompt_cache_key = Some(vault.protect_text(&key));
    }
    for model in definition.models.values_mut() {
        if let Some(body) = &mut model.extra_body {
            object(vault, body);
        }
        if let Some(StructuredOutput::Format(format)) = &mut model.structured_output {
            object(vault, &mut format.schema);
            format.name = vault.protect_text(&format.name);
        }
        for variant in model.variants.iter_mut().flat_map(|v| v.values_mut()) {
            if let Some(body) = &mut variant.body {
                object(vault, body);
            }
        }
    }
    definition
}
