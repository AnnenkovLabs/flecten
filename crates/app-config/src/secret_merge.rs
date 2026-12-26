use fl_base::strings::{trim, trim_trailing_slashes};
use fl_base::{Error, Result};
use fl_config::{HarnessConfig, McpServerConfig, ModelConfig, ProviderAuth, ProviderConfig};
use fl_proto::hooks::{HookConfiguration, HookName};
use indexmap::IndexMap;

use crate::SECRET_MASK;
use crate::image_secrets::merge_image_secrets;
use crate::web_search_secrets::merge_web_search_secrets;

type Values = IndexMap<String, String>;

/// Puts the saved value back in place of each mask.
pub(crate) fn merge_values(
    label: &str,
    input: &Values,
    previous: Option<&Values>,
) -> Result<Values> {
    input
        .iter()
        .map(|(key, value)| {
            if value != SECRET_MASK {
                return Ok((key.clone(), value.clone()));
            }
            let saved = previous.and_then(|values| values.get(key)).ok_or_else(|| {
                Error::invalid(format!(
                    "{label}: cannot keep masked entry \"{key}\" because it was not saved"
                ))
            })?;
            Ok((key.clone(), saved.clone()))
        })
        .collect()
}

/// Refuses a mask where the saved value would go to another destination.
pub(crate) fn reject_masked(label: &str, input: &Values) -> Result<()> {
    match input.iter().find(|(_, value)| *value == SECRET_MASK) {
        Some((key, _)) => Err(Error::invalid(format!(
            "{label}: masked entry \"{key}\" cannot be used with a different baseUrl or proxy"
        ))),
        None => Ok(()),
    }
}

/// The values to save: masks restored when the destination is the same, refused otherwise.
fn restore(label: &str, input: &Values, previous: Option<&Values>, same: bool) -> Result<Values> {
    if !same {
        reject_masked(label, input)?;
    }
    merge_values(label, input, previous.filter(|_| same))
}

/// Whether two provider entries send their key to the same place.
pub(crate) fn same_destination(input: &ProviderConfig, previous: &ProviderConfig) -> bool {
    let address = |url: &str| trim_trailing_slashes(trim(url)).to_owned();
    !previous.base_url.is_empty()
        && address(&input.base_url) == address(&previous.base_url)
        && input.proxy.as_deref().unwrap_or("") == previous.proxy.as_deref().unwrap_or("")
}

fn merge_auth(
    id: &str,
    input: Option<&ProviderAuth>,
    previous: Option<&ProviderAuth>,
    allow_mask: bool,
) -> Result<Option<ProviderAuth>> {
    let Some(input) = input else { return Ok(None) };
    if input.command != SECRET_MASK {
        if input.args.iter().any(|arg| arg.contains("[redacted")) {
            return Err(Error::invalid(format!(
                "provider \"{id}\": re-enter auth command arguments after changing the auth command"
            )));
        }
        return Ok(Some(input.clone()));
    }
    let Some(previous) = previous.filter(|_| allow_mask) else {
        return Err(Error::invalid(format!(
            "provider \"{id}\": cannot keep a masked auth command after changing baseUrl or proxy"
        )));
    };
    Ok(Some(ProviderAuth {
        command: previous.command.clone(),
        args: previous.args.clone(),
        ..input.clone()
    }))
}

pub(crate) fn merge_model_secrets(
    label: &str,
    input: &ModelConfig,
    previous: Option<&ModelConfig>,
    allow_mask: bool,
) -> Result<ModelConfig> {
    let mut next = input.clone();
    if let Some(headers) = &mut next.headers {
        let saved = previous.and_then(|model| model.headers.as_ref());
        *headers = restore(&format!("{label} headers"), headers, saved, allow_mask)?;
    }
    for (id, variant) in next.variants.iter_mut().flatten() {
        if let Some(headers) = &mut variant.headers {
            let saved = previous.and_then(|model| model.variants.as_ref()?.get(id));
            let saved = saved.and_then(|variant| variant.headers.as_ref());
            let label = format!("{label} variant \"{id}\" headers");
            *headers = restore(&label, headers, saved, allow_mask)?;
        }
    }
    Ok(next)
}

fn merge_models(
    label: &str,
    input: &IndexMap<String, ModelConfig>,
    previous: Option<&IndexMap<String, ModelConfig>>,
    allow_mask: bool,
) -> Result<IndexMap<String, ModelConfig>> {
    input
        .iter()
        .map(|(model, entry)| {
            let saved = previous.and_then(|models| models.get(model));
            let label = format!("{label} \"{model}\"");
            Ok((
                model.clone(),
                merge_model_secrets(&label, entry, saved, allow_mask)?,
            ))
        })
        .collect()
}

fn merge_provider(
    id: &str,
    input: &ProviderConfig,
    previous: Option<&ProviderConfig>,
    clear_key: bool,
) -> Result<ProviderConfig> {
    let allow_mask = previous.is_some_and(|previous| same_destination(input, previous));
    let saved_key = previous
        .and_then(|p| p.api_key.as_ref())
        .filter(|_| allow_mask);
    let api_key = match input.api_key.as_deref() {
        _ if clear_key => None,
        Some(SECRET_MASK) => Some(saved_key.cloned().ok_or_else(|| {
            Error::invalid(format!(
                "provider \"{id}\": cannot keep a masked apiKey after changing baseUrl or proxy"
            ))
        })?),
        Some(key) => Some(key.to_owned()),
        None => saved_key.cloned(),
    };
    let auth = previous.and_then(|p| p.auth.as_ref());
    let auth = merge_auth(id, input.auth.as_ref(), auth, allow_mask)?;
    let mut next = input.clone();
    next.models = merge_models(
        &format!("provider \"{id}\" model"),
        &input.models,
        previous.map(|p| &p.models),
        allow_mask,
    )?;
    next.headers = restore(
        &format!("provider \"{id}\" headers"),
        &input.headers,
        previous.map(|p| &p.headers),
        allow_mask,
    )?;
    if let Some(baseline) = &input.model_metadata_baseline {
        next.model_metadata_baseline = Some(merge_models(
            &format!("provider \"{id}\" model metadata"),
            baseline,
            previous.and_then(|p| p.model_metadata_baseline.as_ref()),
            allow_mask,
        )?);
    }
    next.api_key = api_key.filter(|key| !key.is_empty());
    next.auth = auth;
    Ok(next)
}

fn merge_server(
    id: &str,
    input: &McpServerConfig,
    saved: Option<&McpServerConfig>,
) -> Result<McpServerConfig> {
    use McpServerConfig::{Http, Stdio};
    let env_label = format!("mcp server \"{id}\" env");
    let mut next = input.clone();
    match &mut next {
        Stdio(server) => {
            let saved = match saved {
                Some(Stdio(saved)) => Some(saved),
                _ => None,
            };
            let saved = saved.filter(|s| {
                server.command == s.command && server.args == s.args && server.cwd == s.cwd
            });
            server.env = restore(
                &env_label,
                &server.env,
                saved.map(|s| &s.env),
                saved.is_some(),
            )?;
        }
        Http(server) => {
            let saved = match saved {
                Some(Http(saved)) if saved.url == server.url => Some(saved),
                _ => None,
            };
            let same = saved.is_some();
            if let Some(env) = &mut server.env {
                *env = restore(&env_label, env, saved.and_then(|s| s.env.as_ref()), same)?;
            }
            server.headers = restore(
                &format!("mcp server \"{id}\" headers"),
                &server.headers,
                saved.map(|s| &s.headers),
                same,
            )?;
            if let Some(oauth) = &mut server.oauth
                && oauth.client_secret.as_deref() == Some(SECRET_MASK)
            {
                let kept = saved.and_then(|s| s.oauth.as_ref()?.client_secret.clone());
                let kept = kept.filter(|secret| !secret.is_empty()).ok_or_else(|| {
                    Error::invalid(format!(
                        "mcp server \"{id}\": enter the client secret again"
                    ))
                })?;
                oauth.client_secret = Some(kept);
            }
        }
    }
    Ok(next)
}

fn same_hook(left: &HookConfiguration, right: &HookConfiguration) -> bool {
    left.kind == right.kind && left.url == right.url && left.command == right.command
}

/// Each hook takes its secrets from the saved hook that does the same thing; the one at its own
/// place wins, so deleting or moving a hook does not lose the others.
fn merge_hooks(
    event: HookName,
    hooks: &mut [HookConfiguration],
    previous: &[HookConfiguration],
) -> Result<()> {
    for (index, hook) in hooks.iter_mut().enumerate() {
        let saved = previous
            .get(index)
            .filter(|saved| same_hook(hook, saved))
            .or_else(|| previous.iter().find(|saved| same_hook(hook, saved)));
        let same = saved.is_some();
        let event = event.as_str();
        if let Some(headers) = &mut hook.headers {
            let previous = saved.and_then(|s| s.headers.as_ref());
            *headers = restore(&format!("hook {event} headers"), headers, previous, same)?;
        }
        if let Some(env) = &mut hook.env {
            let previous = saved.and_then(|s| s.env.as_ref());
            *env = restore(&format!("hook {event} env"), env, previous, same)?;
        }
    }
    Ok(())
}

/// The settings to save: what the screen sent, with the saved secrets back in place of the masks.
/// `clear` names the keys the user removed.
pub fn merge_secrets(
    input: &HarnessConfig,
    current: &HarnessConfig,
    clear: &[String],
) -> Result<HarnessConfig> {
    let mut next = input.clone();
    for (id, provider) in &mut next.providers {
        let clear_key = clear.contains(id);
        *provider = merge_provider(id, provider, current.providers.get(id), clear_key)?;
    }
    for (id, server) in &mut next.mcp.servers {
        *server = merge_server(id, server, current.mcp.servers.get(id))?;
    }
    for &event in HookName::ALL {
        merge_hooks(event, next.hooks.get_mut(event), current.hooks.get(event))?;
    }
    let current_search = current.web_search.as_ref();
    merge_web_search_secrets(next.web_search.as_mut(), current_search, clear)?;
    merge_image_secrets(next.images.as_mut(), current.images.as_ref(), clear)?;
    Ok(next)
}
