//! From the file's JSON to checked settings, with messages that name the field.

use fl_base::json::{Issue, read};
use fl_base::{Error, Result};
use serde_json::{Map, Value};

use crate::schema::{CONFIG_SCHEMA_VERSION, HarnessConfig, ProviderConfig};

const TOP_LEVEL: &[&str] = &[
    "schemaVersion",
    "useDefaults",
    "permissions",
    "sandbox",
    "lines",
    "server",
    "provider",
    "model",
    "variant",
    "reasoning",
    "providers",
    "voice",
    "vr",
    "vision",
    "webSearch",
    "images",
    "smallTasks",
    "twin",
    "translation",
    "conversation",
    "skills",
    "failover",
    "transport",
    "mcp",
    "hooks",
    "terminal",
    "checkpoints",
    "sessions",
    "sandboxes",
    "budgets",
    "update",
    "telemetry",
    "onboarding",
    "modules",
    "commands",
    "modes",
    "subagents",
    "ui",
    "maxOutputTokens",
    "catalog",
    "context",
    "loop",
    "tools",
];

/// One provider entry of the file over the shipped one.
fn overlay(base: &mut Map<String, Value>, entry: Map<String, Value>) {
    for (key, value) in entry {
        match (base.get_mut(&key), value) {
            (Some(Value::Object(inner)), Value::Object(value))
                if key == "headers" || key == "models" =>
            {
                inner.extend(value);
            }
            (_, value) => {
                base.insert(key, value);
            }
        }
    }
}

/// Lays the file's providers over the shipped ones, so that a partial entry keeps the rest of
/// the shipped entry instead of the schema defaults.
fn merge_providers(input: &mut Map<String, Value>) -> Result<()> {
    if input.get("useDefaults") == Some(&Value::Bool(false)) {
        input
            .entry("providers")
            .or_insert_with(|| Value::Object(Map::new()));
        return Ok(());
    }
    let own = match input.get("providers") {
        None => Map::new(),
        Some(Value::Object(own)) => own.clone(),
        // Not a map: left for the check to report.
        Some(_) => return Ok(()),
    };
    let Value::Object(mut merged) = serde_json::to_value(crate::defaults::builtin_providers())?
    else {
        return Ok(());
    };
    for (id, entry) in own {
        match (merged.get_mut(&id), entry) {
            (Some(Value::Object(base)), Value::Object(entry)) => overlay(base, entry),
            (_, entry) => {
                merged.insert(id, entry);
            }
        }
    }
    input.insert("providers".to_owned(), Value::Object(merged));
    Ok(())
}

/// Parses migrated JSON. The error lists `path reason` entries joined by "; ".
pub(crate) fn parse(input: &Value) -> std::result::Result<HarnessConfig, String> {
    let Value::Object(object) = input else {
        return Err("Invalid input: expected object".to_owned());
    };
    let unknown: Vec<String> = object
        .keys()
        .filter(|key| !TOP_LEVEL.contains(&key.as_str()))
        .map(|key| format!("\"{key}\""))
        .collect();
    if !unknown.is_empty() {
        return Err(format!(
            "unknown top-level config key(s) {}; remove or migrate the config to schemaVersion {CONFIG_SCHEMA_VERSION}",
            unknown.join(", ")
        ));
    }
    let mut object = object.clone();
    merge_providers(&mut object).map_err(|e| e.to_string())?;
    // The struct has defaults for both, but an entry of its own must name them.
    let providers = object.get("providers").and_then(Value::as_object);
    for (id, entry) in providers.into_iter().flatten() {
        for key in ["protocol", "baseUrl"] {
            if entry.as_object().is_some_and(|e| !e.contains_key(key)) {
                return Err(format!("providers.{id}.{key} is required"));
            }
        }
    }
    let mut config: HarnessConfig = read(Value::Object(object)).map_err(described)?;
    crate::defaults::fill_known(&mut config.providers);
    let issues = crate::validate::validate(&mut config);
    if issues.is_empty() {
        return Ok(config);
    }
    Err(issues
        .into_iter()
        .map(described)
        .collect::<Vec<_>>()
        .join("; "))
}

fn described(issue: Issue) -> String {
    if issue.path.is_empty() {
        issue.message
    } else {
        format!("{} {}", issue.path, issue.message)
    }
}

/// The settings as the settings screen sends them. Shipped providers are not added, so one that the
/// user removed stays away.
pub fn parse_config(mut input: Value) -> Result<HarnessConfig> {
    if let Value::Object(fields) = &mut input {
        fields.insert("useDefaults".to_owned(), Value::Bool(false));
    }
    parse(&input).map_err(Error::invalid)
}

/// Checks settings changed in memory, and trims what they may pad.
pub fn validate_config(config: &mut HarnessConfig) -> Result<()> {
    let issues = crate::validate::validate(config);
    if issues.is_empty() {
        return Ok(());
    }
    let text: Vec<String> = issues.iter().map(ToString::to_string).collect();
    Err(Error::invalid(text.join("; ")))
}

/// One provider entry as the settings screen sends it, checked like an entry of the file.
pub fn parse_provider_config(input: Value) -> Result<ProviderConfig> {
    for key in ["protocol", "baseUrl"] {
        if input.get(key).is_none() {
            return Err(Error::invalid(format!("{key} is required")));
        }
    }
    let mut provider: ProviderConfig =
        read(input).map_err(|issue| Error::invalid(described(issue)))?;
    crate::validate::provider(&mut provider, "provider")
        .map_err(|issue| Error::invalid(format!("{} {}", issue.path, issue.message)))?;
    Ok(provider)
}
