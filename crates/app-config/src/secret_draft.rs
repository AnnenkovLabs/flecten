use fl_base::{Error, Result};
use fl_config::{HarnessConfig, ProviderAuth, ProviderConfig, parse_provider_config};
use serde_json::Value;

use crate::SECRET_MASK;
use crate::secret_merge::{merge_model_secrets, merge_values, reject_masked, same_destination};

/// An unsaved provider from the settings screen, for a check. It never runs a new command and
/// never reads another variable than the saved entry does.
pub fn draft_provider_config(
    input: Value,
    current: &HarnessConfig,
    provider_id: Option<&str>,
) -> Result<ProviderConfig> {
    let parsed = parse_provider_config(input)?;
    let previous = provider_id.and_then(|id| current.providers.get(id));
    let allow_mask = previous.is_some_and(|previous| same_destination(&parsed, previous));
    let saved = previous.filter(|_| allow_mask);
    let fail = |message: &str| Err(Error::invalid(message));
    let masked_command = |auth: &ProviderAuth| auth.command == SECRET_MASK;
    if parsed
        .auth
        .as_ref()
        .is_some_and(|auth| !masked_command(auth))
    {
        return fail("provider draft cannot include auth.command; save the provider first");
    }
    if parsed.auth.is_some() && saved.and_then(|p| p.auth.as_ref()).is_none() {
        return fail("provider draft cannot reuse a masked auth command");
    }
    if parsed.api_key_env.is_some()
        && parsed.api_key_env != previous.and_then(|p| p.api_key_env.clone())
    {
        return fail("provider draft cannot change apiKeyEnv; save the provider first");
    }
    let saved_key = saved.and_then(|p| p.api_key.clone());
    let api_key = match parsed.api_key.as_deref() {
        Some(SECRET_MASK) => match saved_key {
            Some(key) => Some(key),
            None => return fail("provider draft cannot reuse a masked apiKey"),
        },
        Some(key) => Some(key.to_owned()),
        None => saved_key,
    };
    let label = "provider draft headers";
    if !allow_mask {
        reject_masked(label, &parsed.headers)?;
    }
    let mut next = parsed.clone();
    next.headers = merge_values(label, &parsed.headers, saved.map(|p| &p.headers))?;
    for (id, model) in &mut next.models {
        let label = format!("provider draft model \"{id}\"");
        let saved = previous.and_then(|p| p.models.get(id));
        *model = merge_model_secrets(&label, model, saved, allow_mask)?;
    }
    next.api_key = api_key.filter(|key| !key.is_empty());
    next.auth = match (parsed.auth, previous.and_then(|p| p.auth.as_ref())) {
        (Some(auth), Some(previous)) => Some(ProviderAuth {
            command: previous.command.clone(),
            args: previous.args.clone(),
            ..auth
        }),
        _ => None,
    };
    Ok(next)
}
