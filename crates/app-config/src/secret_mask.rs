use fl_base::redact::redact;
use fl_config::{HarnessConfig, McpServerConfig, ModelConfig};
use indexmap::IndexMap;

use crate::image_secrets::sanitize_images;
use crate::web_search_secrets::sanitize_web_search;

/// What the settings screen shows in place of a saved secret.
pub const SECRET_MASK: &str = "[saved]";

pub(crate) fn mask_values(values: &mut IndexMap<String, String>) {
    for value in values.values_mut() {
        SECRET_MASK.clone_into(value);
    }
}

pub(crate) fn mask_model(model: &mut ModelConfig) {
    if let Some(headers) = &mut model.headers {
        mask_values(headers);
    }
    for variant in model.variants.iter_mut().flat_map(IndexMap::values_mut) {
        if let Some(headers) = &mut variant.headers {
            mask_values(headers);
        }
    }
}

/// The settings without their secrets.
pub fn sanitize(config: &HarnessConfig) -> HarnessConfig {
    let mut next = config.clone();
    for provider in next.providers.values_mut() {
        provider.api_key = None;
        mask_values(&mut provider.headers);
        if let Some(auth) = &mut provider.auth {
            SECRET_MASK.clone_into(&mut auth.command);
            for arg in &mut auth.args {
                *arg = redact(arg).into_owned();
            }
        }
        provider.models.values_mut().for_each(mask_model);
        let baseline = provider.model_metadata_baseline.iter_mut();
        baseline.flat_map(IndexMap::values_mut).for_each(mask_model);
    }
    for server in next.mcp.servers.values_mut() {
        match server {
            McpServerConfig::Stdio(server) => mask_values(&mut server.env),
            McpServerConfig::Http(server) => {
                if let Some(env) = &mut server.env {
                    mask_values(env);
                }
                mask_values(&mut server.headers);
                if let Some(secret) = server.oauth.as_mut().and_then(|o| o.client_secret.as_mut())
                    && !secret.is_empty()
                {
                    SECRET_MASK.clone_into(secret);
                }
            }
        }
    }
    for &event in fl_proto::hooks::HookName::ALL {
        for hook in next.hooks.get_mut(event) {
            if let Some(headers) = &mut hook.headers {
                mask_values(headers);
            }
            if let Some(env) = &mut hook.env {
                mask_values(env);
            }
        }
    }
    sanitize_web_search(next.web_search.as_mut());
    sanitize_images(next.images.as_mut());
    next
}
