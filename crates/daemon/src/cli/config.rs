//! The settings and variables a headless run starts with.

use std::path::PathBuf;

use fl_base::{Error, Result, hash};
use fl_config::{HarnessConfig, load_config};
use fl_proto::access_mode::{AccessMode, access_preset};
use fl_store::project_trust::save_project_trust;
use serde_json::{Map, Value, json};

use super::args::{Mode, Options};

/// The settings `base` as the flags change them.
pub(super) fn headless_config(base: &HarnessConfig, options: &Options) -> Result<Value> {
    let mut next = serde_json::to_value(base)?;
    let Value::Object(root) = &mut next else {
        return Err(Error::internal("the settings are not an object"));
    };
    set(
        root,
        "conversation",
        "enabled",
        json!(!options.single_session),
    );
    set(root, "catalog", "autoRefresh", false.into());
    if let Some(mode) = options.access_mode {
        let preset = access_preset(mode, cfg!(windows));
        merge(
            root,
            "permissions",
            serde_json::to_value(preset.permissions)?,
        );
        merge(root, "sandbox", serde_json::to_value(preset.sandbox)?);
    }
    if options.no_sandbox {
        set(root, "sandbox", "enabled", false.into());
    }
    if options.no_checkpoints {
        set(root, "checkpoints", "shell", false.into());
    }
    if options.no_telemetry {
        set(root, "telemetry", "enabled", false.into());
    }
    if options.benchmark {
        root.insert("skills".into(), json!({ "sources": [], "builtin": false }));
    } else if options.headless {
        let mut skills = json!({ "sources": base.skills.sources, "builtin": false });
        if let Some(trust) = &base.skills.trust {
            skills["trust"] = serde_json::to_value(trust)?;
        }
        root.insert("skills".into(), skills);
    }
    if let Some(turns) = options.max_turns {
        set(root, "loop", "maxTurns", turns.into());
    }
    if let Some(cost) = options.max_cost_usd {
        set(root, "budgets", "maxCostUsd", cost.into());
    }
    if let Some(timeout) = options.timeout_ms {
        set(root, "budgets", "maxWallClockMs", timeout.into());
    }
    if let Some(provider) = &options.provider {
        root.insert("provider".into(), provider.as_str().into());
    }
    if let Some(model) = &options.model {
        root.insert("model".into(), model.as_str().into());
    }
    if let Some(effort) = options.reasoning {
        root.insert("reasoning".into(), effort.as_str().into());
    }
    let active = root
        .get("provider")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let providers = object(root, "providers");
    if let Some(url) = &options.base_url {
        match providers.get_mut(&active) {
            Some(provider) => provider["baseUrl"] = url.as_str().into(),
            None => {
                let provider = json!({ "protocol": "openai-chat", "baseUrl": url });
                providers.insert(active.clone(), provider);
            }
        }
    }
    if let Some(key) = &options.api_key
        && let Some(Value::Object(provider)) = providers.get_mut(&active)
    {
        provider.insert("apiKey".into(), key.as_str().into());
        provider.shift_remove("apiKeyEnv");
    }
    Ok(next)
}

fn object<'a>(root: &'a mut Map<String, Value>, key: &str) -> &'a mut Map<String, Value> {
    let entry = root.entry(key).or_insert(Value::Null);
    if !entry.is_object() {
        *entry = Value::Object(Map::new());
    }
    match entry {
        Value::Object(fields) => fields,
        _ => unreachable!("just made an object"),
    }
}

fn set(root: &mut Map<String, Value>, section: &str, key: &str, value: Value) {
    object(root, section).insert(key.to_owned(), value);
}

fn merge(root: &mut Map<String, Value>, section: &str, fields: Value) {
    if let Value::Object(fields) = fields {
        object(root, section).extend(fields);
    }
}

/// Removes the temporary settings, which may hold a key.
#[derive(Debug, Default)]
pub(super) struct Prepared {
    temp: Option<PathBuf>,
}

impl Drop for Prepared {
    fn drop(&mut self) {
        if let Some(temp) = &self.temp {
            let _ = std::fs::remove_dir_all(temp);
        }
    }
}

fn set_variable(name: &str, value: impl AsRef<std::ffi::OsStr>) {
    // SAFETY: `run_cli` is called before the program starts a thread, and the runtime that read
    // the settings has ended.
    unsafe { std::env::set_var(name, value) }
}

pub(super) fn prepare(options: &Options) -> Result<Prepared> {
    let mut prepared = Prepared::default();
    if let Some(state) = &options.state_dir {
        std::fs::create_dir_all(state)?;
        set_variable("FLECTEN_STATE_DIR", state);
    }
    if options.mode != Mode::Headless {
        return Ok(prepared);
    }
    set_variable("FLECTEN_CLI_HEADLESS", "1");
    let flags = [
        ("FLECTEN_HEADLESS", options.headless || options.benchmark),
        ("FLECTEN_BENCHMARK", options.benchmark),
        ("FLECTEN_NO_CRITIC", options.no_critic),
        ("FLECTEN_NO_MEMORY", options.no_memory),
    ];
    for (name, _) in flags.iter().filter(|(_, on)| *on) {
        set_variable(name, "1");
    }
    if options.no_telemetry {
        set_variable("FLECTEN_TELEMETRY", "0");
    }
    let values = [
        ("FLECTEN_ARCHETYPE", options.archetype.as_deref()),
        ("FLECTEN_PROVIDER", options.provider.as_deref()),
        ("FLECTEN_MODEL", options.model.as_deref()),
        ("FLECTEN_BASE_URL", options.base_url.as_deref()),
        ("FLECTEN_API_KEY", options.api_key.as_deref()),
        ("FLECTEN_REASONING", options.reasoning.map(|r| r.as_str())),
    ];
    for (name, value) in values {
        if let Some(value) = value {
            set_variable(name, value);
        }
    }

    let explicit = fl_base::env::product("CONFIG").map(PathBuf::from);
    let resolved = {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let base = runtime.block_on(load_config(&options.cwd, explicit.as_deref()))?;
        headless_config(&base, options)?
    };
    let folder = match &options.state_dir {
        Some(state) => state.clone(),
        None => {
            let temp = std::env::temp_dir().join(format!("flecten-cli-{}", hash::uuid()));
            fl_base::fs::create_dir_durable(&temp, Some(0o700))?;
            prepared.temp = Some(temp.clone());
            temp
        }
    };
    let file = folder.join("headless.config.json");
    let text = format!("{}\n", fl_base::json::stringify_pretty(&resolved));
    fl_base::fs::write_atomic_sync(&file, text.as_bytes(), Some(0o600))?;
    set_variable("FLECTEN_CONFIG", &file);
    set_variable("FLECTEN_PROFILE", &folder);
    if options.access_mode == Some(AccessMode::Full) || options.benchmark {
        save_project_trust(
            &options.cwd,
            &options.cwd,
            fl_base::paths::ProjectTrust::Trusted,
        )?;
    }
    Ok(prepared)
}
