//! What `flecten calibrate` found out about a model, kept beside the settings.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use fl_base::fs::{create_dir_durable, read_optional, write_atomic_sync};
use fl_base::json::{self, JsonObject, stringify_pretty};
use fl_base::paths::{home_dir, resolve};
use fl_base::{Error, Result, env};
use fl_events::prompt_stamp::HarnessArchetype;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::model_profile::EditFormat;

const FILE: &str = "calibrated-profiles.json";
const CACHE: Duration = Duration::from_secs(10);
const MAX_BYTES: u64 = 4 * 1024 * 1024;

/// The profile that suits a model best, measured on this computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibratedModelProfile {
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    pub archetype: HarnessArchetype,
    pub edit_format: EditFormat,
    pub python_edit_format: EditFormat,
    /// ISO time.
    pub calibrated_at: String,
}

type Profiles = Arc<HashMap<String, CalibratedModelProfile>>;

/// The profiles read last. Every request asks for them, and they change about never.
static CACHED: Mutex<Option<(PathBuf, Instant, Profiles)>> = Mutex::new(None);

/// The file of the profiles: in `state_dir`, in `FLECTEN_STATE_DIR` or in `~/.flecten`.
pub fn calibrated_profiles_path(state_dir: Option<&str>) -> PathBuf {
    let given = state_dir.map(str::trim).filter(|dir| !dir.is_empty());
    match given
        .map(str::to_owned)
        .or_else(|| env::text("FLECTEN_STATE_DIR"))
    {
        Some(dir) => resolve(Path::new(&dir)).join(FILE),
        None => home_dir().join(".flecten").join(FILE),
    }
}

/// The name of a profile in the file: `provider/model` in lower case.
pub fn calibrated_profile_key(model: &str, provider: Option<&str>) -> String {
    let model = model.trim().to_lowercase();
    match provider.map(|provider| provider.trim().to_lowercase()) {
        Some(provider) if !provider.is_empty() => format!("{provider}/{model}"),
        _ => model,
    }
}

/// The profile of a model at a provider, or that of the model at any provider.
pub fn load_calibrated_profile(
    model: &str,
    provider: Option<&str>,
    state_dir: Option<&str>,
) -> Option<CalibratedModelProfile> {
    if model.trim().is_empty() {
        return None;
    }
    let profiles = cached(&calibrated_profiles_path(state_dir));
    let find = |provider| profiles.get(&calibrated_profile_key(model, provider));
    find(provider).or_else(|| find(None)).cloned()
}

/// Saves a profile beside the others. A file that cannot be read is an error and stays as it is.
pub fn save_calibrated_profile(
    profile: &CalibratedModelProfile,
    state_dir: Option<&str>,
) -> Result<()> {
    let path = calibrated_profiles_path(state_dir);
    let mut profiles = read(&path)?;
    let entry = serde_json::to_value(profile)?;
    let key = calibrated_profile_key(&profile.model, profile.provider.as_deref());
    profiles.insert(key, entry);
    if let Some(folder) = path.parent() {
        create_dir_durable(folder, None)?;
    }
    let mut text = stringify_pretty(&json!({ "version": 1, "profiles": profiles }));
    text.push('\n');
    write_atomic_sync(&path, text.as_bytes(), Some(0o600))?;
    *CACHED.lock().unwrap_or_else(PoisonError::into_inner) = None;
    Ok(())
}

fn read(path: &Path) -> Result<JsonObject> {
    let Some(bytes) = read_optional(path, MAX_BYTES)? else {
        return Ok(JsonObject::new());
    };
    let unreadable = || {
        Error::invalid(format!(
            "The model profiles in {} are not valid JSON.",
            path.display()
        ))
    };
    let text = String::from_utf8(bytes).map_err(|_| unreadable())?;
    match json::parse(&text).map_err(|_| unreadable())? {
        Value::Object(mut store) => match store.remove("profiles") {
            Some(Value::Object(profiles)) => Ok(profiles),
            _ => Ok(JsonObject::new()),
        },
        _ => Err(unreadable()),
    }
}

fn cached(path: &Path) -> Profiles {
    let mut cached = CACHED.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((known, at, profiles)) = &*cached
        && known == path
        && at.elapsed() < CACHE
    {
        return profiles.clone();
    }
    let valid = |(key, entry): (String, Value)| {
        let profile: CalibratedModelProfile = fl_base::json::from_value(entry).ok()?;
        (!profile.model.trim().is_empty()).then(|| (key.to_lowercase(), profile))
    };
    let profiles = read(path).unwrap_or_default();
    let profiles: Profiles = Arc::new(profiles.into_iter().filter_map(valid).collect());
    *cached = Some((path.to_owned(), Instant::now(), profiles.clone()));
    profiles
}
