//! Which file holds the settings.

use std::path::{Path, PathBuf};

use crate::env_overlay::LoadEnv;

pub const CONFIG_FILE: &str = "flecten.config.json";
const LEGACY_CONFIG_FILE: &str = "liquid.config.json";

/// The global profile's file, unless a path was named.
pub fn profile_path(explicit: Option<&Path>, env: &LoadEnv) -> Option<PathBuf> {
    if explicit.is_some() || env.config.is_some() {
        return None;
    }
    Some(Path::new(env.profile.as_deref()?).join(CONFIG_FILE))
}

/// The named path, or the project's own file.
pub(crate) fn project_config_path(cwd: &Path, explicit: Option<&Path>, env: &LoadEnv) -> PathBuf {
    if let Some(path) = explicit {
        return path.to_owned();
    }
    if let Some(path) = &env.config {
        return path.into();
    }
    let preferred = cwd.join(CONFIG_FILE);
    let legacy = cwd.join(LEGACY_CONFIG_FILE);
    if !preferred.exists() && legacy.exists() {
        legacy
    } else {
        preferred
    }
}

/// The settings file that loading and saving use in `cwd`.
pub fn config_path(cwd: &Path, explicit: Option<&Path>) -> PathBuf {
    let env = LoadEnv::current();
    profile_path(explicit, &env).unwrap_or_else(|| project_config_path(cwd, explicit, &env))
}
