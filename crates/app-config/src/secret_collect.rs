use fl_base::redact::Redactor;
use fl_base::utf16;
use fl_config::{HarnessConfig, McpServerConfig, ProviderConfig};
use fl_proto::hooks::HookName;
use fl_provider_runtime::{chatgpt_pool, is_secret_header};
use indexmap::{IndexMap, IndexSet};

use crate::image_secrets::collect_image_secrets;
use crate::web_search_secrets::collect_web_search_secrets;

pub(crate) type Secrets = IndexSet<String>;

pub(crate) fn add_secret_headers(values: &mut Secrets, headers: Option<&IndexMap<String, String>>) {
    for (name, value) in headers.into_iter().flatten() {
        if is_secret_header(name) {
            values.insert(value.clone());
        }
    }
}

/// Short values would mask ordinary words.
fn long_enough(values: Secrets) -> Vec<String> {
    values
        .into_iter()
        .filter(|value| utf16::len(value) >= 4)
        .collect()
}

/// The secrets of one provider entry.
pub fn provider_secrets(definition: &ProviderConfig) -> Vec<String> {
    let mut values = Secrets::new();
    values.extend(definition.api_key.clone().filter(|key| !key.is_empty()));
    add_secret_headers(&mut values, Some(&definition.headers));
    if let Some(auth) = &definition.auth {
        values.insert(auth.command.clone());
        values.extend(auth.args.iter().cloned());
    }
    let baseline = definition
        .model_metadata_baseline
        .iter()
        .flat_map(IndexMap::values);
    for model in definition.models.values().chain(baseline) {
        add_secret_headers(&mut values, model.headers.as_ref());
        for variant in model.variants.iter().flat_map(IndexMap::values) {
            add_secret_headers(&mut values, variant.headers.as_ref());
        }
    }
    long_enough(values)
}

/// Every secret the settings name, so that logs and tool output can be cleaned of them.
pub fn config_secrets(config: &HarnessConfig) -> Vec<String> {
    let mut values = Secrets::new();
    for provider in config.providers.values() {
        values.extend(provider_secrets(provider));
        if let Some(name) = provider.api_key_env.as_deref() {
            values.extend(std::env::var(name).ok());
        }
    }
    for server in config.mcp.servers.values() {
        match server {
            McpServerConfig::Stdio(server) => values.extend(server.env.values().cloned()),
            McpServerConfig::Http(server) => {
                values.extend(server.env.iter().flat_map(IndexMap::values).cloned());
                values.extend(server.headers.values().cloned());
                values.extend(server.oauth.as_ref().and_then(|o| o.client_secret.clone()));
            }
        }
    }
    for &event in HookName::ALL {
        for hook in config.hooks.get(event) {
            values.extend(hook.headers.iter().flat_map(IndexMap::values).cloned());
            values.extend(hook.env.iter().flat_map(IndexMap::values).cloned());
        }
    }
    collect_web_search_secrets(config.web_search.as_ref(), &mut values);
    collect_image_secrets(config.images.as_ref(), &mut values);
    values.extend(chatgpt_pool().secrets());
    long_enough(values)
}

/// `text` without these secrets and anything shaped like a credential.
pub fn redact_secrets(text: &str, secrets: &[String]) -> String {
    Redactor::new(secrets).text(text).into_owned()
}

/// An error message without the secrets of the provider it came from.
pub fn redact_provider_error(message: &str, definition: Option<&ProviderConfig>) -> String {
    redact_secrets(
        message,
        &definition.map(provider_secrets).unwrap_or_default(),
    )
}
