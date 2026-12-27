//! What the settings screen reads and saves. Several windows and the agent change the settings, so
//! a draft gives only what it changed itself.

use std::sync::Arc;

use fl_agent_services::{choose_model, validate_model_choice};
use fl_app_config::{config_with_access_mode, merge_secrets, sanitize};
use fl_base::json::JsonObject;
use fl_base::{BoxFuture, Error, Result};
use fl_config::{HarnessConfig, parse_config, with_model_choice};
use fl_exec::list_shell_profiles;
use fl_proto::model_choice::ModelChoice;
use fl_proto::model_draft::merge_model_draft;
use serde_json::{Map, Value, json};

use super::{AppInfo, AppService};

/// These are no sections: providers are merged one by one, the rest never comes from a draft.
const NO_SECTIONS: [&str; 3] = ["providers", "useDefaults", "schemaVersion"];
/// What a choice of the model consists of.
const CHOICE: [&str; 4] = ["provider", "model", "reasoning", "variant"];

/// What the settings screen saves.
pub(crate) struct SettingsDraft {
    pub config: Value,
    /// The settings the draft was started from.
    pub baseline: Option<Value>,
    /// Names of the keys that the user removed.
    pub clear: Vec<String>,
}

fn fields(config: &HarnessConfig) -> Result<JsonObject> {
    match serde_json::to_value(config)? {
        Value::Object(fields) => Ok(fields),
        _ => Err(Error::internal("The settings are not an object.")),
    }
}

/// Sections that the draft left as they were take what somebody else saved meanwhile.
fn merge_sections(
    next: &mut JsonObject,
    draft: &JsonObject,
    live: &JsonObject,
    baseline: &JsonObject,
    clear: &[String],
) {
    let clears = |prefix| clear.iter().any(|name| name.starts_with(prefix));
    let (clears_search, clears_images) = (clears("webSearch."), clears("images:"));
    let mut keys: Vec<&String> = live.keys().collect();
    keys.extend(draft.keys().filter(|key| !live.contains_key(*key)));
    for key in keys {
        let is_cleared =
            (key == "webSearch" && clears_search) || (key == "images" && clears_images);
        if NO_SECTIONS.contains(&key.as_str()) || is_cleared || draft.get(key) != baseline.get(key)
        {
            continue;
        }
        match live.get(key) {
            Some(value) => next.insert(key.clone(), value.clone()),
            None => next.shift_remove(key),
        };
    }
    let provider = next
        .get("provider")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let is_known = next
        .get("providers")
        .is_some_and(|all| all.get(provider).is_some());
    if !is_known {
        for key in CHOICE {
            match draft.get(key) {
                Some(value) => next.insert(key.to_owned(), value.clone()),
                None => next.shift_remove(key),
            };
        }
    }
}

/// Models that a refresh or a probe learned meanwhile stay, unless the draft changed them.
fn merge_models(next: &mut JsonObject, live: &JsonObject, baseline: &JsonObject) {
    let empty = Map::new();
    let Some(Value::Object(providers)) = next.get_mut("providers") else {
        return;
    };
    for (id, provider) in providers {
        let (Some(saved), Some(original)) = (
            live.get("providers").and_then(|all| all.get(id)),
            baseline.get("providers").and_then(|all| all.get(id)),
        ) else {
            continue;
        };
        if ["protocol", "baseUrl"]
            .iter()
            .any(|key| provider.get(key) != original.get(key))
        {
            continue;
        }
        for key in ["models", "modelMetadataBaseline"] {
            let of = |entry: &Value| match entry.get(key) {
                Some(Value::Object(models)) => models.clone(),
                _ => empty.clone(),
            };
            let merged = merge_model_draft(&of(saved), &of(provider), &of(original));
            provider[key] = Value::Object(merged);
        }
    }
}

/// The settings to save for a draft over what is in force now.
pub(crate) fn merge_draft(
    draft: &HarnessConfig,
    baseline: Option<&HarnessConfig>,
    live: &HarnessConfig,
    clear: &[String],
) -> Result<HarnessConfig> {
    let mut next = fields(&merge_secrets(draft, live, clear)?)?;
    if let Some(baseline) = baseline {
        let (draft, live, baseline) = (fields(draft)?, fields(live)?, fields(baseline)?);
        merge_sections(&mut next, &draft, &live, &baseline, clear);
        merge_models(&mut next, &live, &baseline);
    }
    let mut next = parse_config(Value::Object(next))?;
    // What the environment replaced stays out of the file.
    next.env = live.env.clone();
    Ok(next)
}

impl AppService {
    /// The settings without their secrets, and what the screen needs beside them.
    pub(crate) fn settings(&self) -> Result<Value> {
        let registry = self.roles.get();
        let issues: Vec<Value> = registry
            .broken
            .iter()
            .map(|file| json!({ "source": file.path, "message": file.message }))
            .collect();
        let roles: Vec<Value> = registry
            .list()
            .iter()
            .map(
                |role| json!({ "id": role.id, "name": role.name, "description": role.description }),
            )
            .collect();
        Ok(json!({
            "config": sanitize(&self.config()),
            "info": self.info(None)?,
            "subagentRoles": roles,
            "subagentRoleIssues": issues,
            "terminalProfiles": list_shell_profiles(None),
        }))
    }

    /// The named providers with their keys, for a computer of the user.
    pub(crate) fn export_providers(&self, names: &[String]) -> Result<Value> {
        let config = self.config();
        let mut exported = Map::new();
        for name in names {
            let provider = config
                .providers
                .get(name)
                .filter(|provider| provider.auth.is_none())
                .filter(|provider| provider.api_key.as_ref().is_some_and(|key| !key.is_empty()));
            let provider = provider.ok_or_else(|| {
                Error::invalid(format!(
                    "{name} has no API key to copy. Sign-ins cannot be copied."
                ))
            })?;
            exported.insert(name.clone(), serde_json::to_value(provider)?);
        }
        Ok(Value::Object(exported))
    }

    pub(crate) async fn set_access_mode(self: &Arc<Self>, mode: String) -> Result<AppInfo> {
        let change = move |config: &HarnessConfig| config_with_access_mode(config, &mode);
        self.commit(Box::new(change), Vec::new()).await?;
        self.info(None)
    }

    pub(crate) async fn save_settings(self: &Arc<Self>, draft: SettingsDraft) -> Result<AppInfo> {
        let config = parse_config(draft.config)?;
        let baseline = draft.baseline.map(parse_config).transpose()?;
        let clear = draft.clear.clone();
        let change =
            move |live: &HarnessConfig| merge_draft(&config, baseline.as_ref(), live, &clear);
        self.save_always(Box::new(change), draft.clear).await?;
        self.info(None)
    }

    /// Picks the model of a chat, or the one that new chats start with.
    pub fn set_model(
        self: &Arc<Self>,
        choice: ModelChoice,
        session_id: Option<String>,
    ) -> BoxFuture<'static, Result<AppInfo>> {
        let app = self.clone();
        Box::pin(async move { app.choose(choice, session_id).await })
    }

    async fn choose(
        self: &Arc<Self>,
        choice: ModelChoice,
        session_id: Option<String>,
    ) -> Result<AppInfo> {
        validate_model_choice(&self.config(), &choice)?;
        let Some(id) = session_id else {
            let change = move |config: &HarnessConfig| Ok(with_model_choice(config, &choice));
            self.commit(Box::new(change), Vec::new()).await?;
            return self.info(None);
        };
        let state = self.state.clone();
        let options = Arc::new(move |id: &str| {
            let (state, id) = (state.clone(), id.to_owned());
            Box::new(move |options: &mut _| state.apply(Some(&id), options)) as _
        });
        let models = Arc::new(self.state.models.clone());
        choose_model(models, self.pool.clone(), options, id.clone(), choice).await?;
        self.info(Some(&id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(value: Value) -> HarnessConfig {
        parse_config(value).expect("the settings of the test")
    }

    fn with_model(model: &str) -> Value {
        json!({ "useDefaults": false, "providers": { "a": {
            "name": "A", "protocol": "openai-chat", "baseUrl": "http://a.test/v1",
            "models": { model: { "name": model } }
        } } })
    }

    #[test]
    fn a_draft_leaves_what_changed_elsewhere_meanwhile() {
        let baseline =
            config(json!({ "sandbox": { "enabled": true }, "terminal": { "scrollback": 500 } }));
        let live =
            config(json!({ "sandbox": { "enabled": true }, "terminal": { "scrollback": 900 } }));
        let draft =
            config(json!({ "terminal": { "scrollback": 500 }, "sandbox": { "enabled": false } }));
        let next = merge_draft(&draft, Some(&baseline), &live, &[]).expect("merged");
        assert_eq!(next.terminal.scrollback, 900);
        assert!(!next.sandbox.enabled);
        // Without a baseline the draft is all there is.
        let next = merge_draft(&draft, None, &live, &[]).expect("merged");
        assert_eq!(next.terminal.scrollback, 500);
    }

    #[test]
    fn a_masked_key_stays_until_it_is_cleared_and_found_models_are_kept() {
        let mut live = with_model("found");
        live["providers"]["a"]["apiKey"] = "key-1".into();
        let (live, shown) = (config(live), config(with_model("old")));
        let next = merge_draft(&shown, Some(&shown), &live, &[]).expect("merged");
        assert_eq!(next.providers["a"].api_key.as_deref(), Some("key-1"));
        assert!(next.providers["a"].models.contains_key("found"));
        let clear = ["a".to_owned()];
        let next = merge_draft(&shown, Some(&shown), &live, &clear).expect("merged");
        assert_eq!(next.providers["a"].api_key, None);
    }
}
