//! Writing the settings: keys go to the secret store, the rest to the file.

use std::path::{Path, PathBuf};

use fl_base::fs::{FileLock, write_atomic};
use fl_base::{Abort, BoxFuture, Result};
use fl_proto::image_generation::{image_secret_key, image_service_address};
use fl_proto::web_search::{web_search_provider_meta, web_search_secret_key};
use serde_json::Value;

use crate::credential::{Service, ServiceKind, bind_provider_credential, bind_service_credential};
use crate::env_overlay::LoadEnv;
use crate::load::{parse_file, read_json};
use crate::mcp_secrets::{mcp_secret_name, take_mcp_secrets};
use crate::path::{profile_path, project_config_path};
use crate::schema::{CONFIG_SCHEMA_VERSION, HarnessConfig};
use crate::secrets::{Secrets, save_secrets};

#[derive(Debug, Clone, Default)]
pub struct SaveOptions {
    /// Secret names whose stored keys are removed.
    pub clear_secrets: Vec<String>,
    /// A named settings file instead of the project's or the profile's.
    pub path: Option<PathBuf>,
    pub abort: Abort,
}

/// Saves the settings and returns the path written.
pub fn save_config(
    cwd: &Path,
    config: &HarnessConfig,
    options: SaveOptions,
) -> BoxFuture<'static, Result<PathBuf>> {
    save_config_with(cwd, config, options, LoadEnv::current())
}

/// `save_config` under another environment.
pub fn save_config_with(
    cwd: &Path,
    config: &HarnessConfig,
    options: SaveOptions,
    env: LoadEnv,
) -> BoxFuture<'static, Result<PathBuf>> {
    let mut cwd = cwd.to_owned();
    let config = config.clone();
    Box::pin(async move {
        let SaveOptions {
            clear_secrets,
            mut path,
            abort,
        } = options;
        if let Some(profile) = profile_path(path.as_deref(), &env) {
            cwd = profile.parent().map(Path::to_owned).unwrap_or_default();
            path = Some(profile);
        }
        abort.check()?;
        let path = project_config_path(&cwd, path.as_deref(), &env);
        let mut lock = target(&path).into_os_string();
        lock.push(".lock");
        let _lock = FileLock::acquire(&PathBuf::from(lock), &abort).await?;
        write_config(&cwd, config, clear_secrets, &path, &abort).await?;
        Ok(path)
    })
}

/// A symlinked settings file keeps its link: the target is replaced.
fn target(path: &Path) -> PathBuf {
    fl_base::paths::real_path(path).unwrap_or_else(|_| path.to_owned())
}

/// Writes under a lock the caller holds.
pub(crate) async fn write_config(
    cwd: &Path,
    mut config: HarnessConfig,
    clear_secrets: Vec<String>,
    path: &Path,
    abort: &Abort,
) -> Result<()> {
    abort.check()?;
    std::mem::take(&mut config.env).revert(&mut config);
    config.schema_version = CONFIG_SCHEMA_VERSION;
    crate::parse::validate_config(&mut config)?;
    // A file the user broke while the app ran is reported, not overwritten.
    let old = read_json(path)?;
    let known = match &old {
        Some(old) => Some(serde_json::to_value(parse_file(path, old)?)?),
        None => None,
    };
    let secrets = take_secrets(&mut config, &clear_secrets)?;
    save_secrets(cwd, secrets, clear_secrets).await?;

    let mut next = serde_json::to_value(&config)?;
    if let (Some(old), Some(known)) = (&old, &known) {
        crate::preserve::keep_unknown(&mut next, old, known);
    }
    let mut text = serde_json::to_string_pretty::<Value>(&next)?;
    text.push('\n');
    write_atomic(&target(path), text.into_bytes(), Some(0o600), abort).await
}

/// Removes every key from the settings and returns the ones to store.
fn take_secrets(config: &mut HarnessConfig, cleared: &[String]) -> Result<Secrets> {
    let mut secrets = Secrets::new();
    for (id, provider) in &mut config.providers {
        let Some(key) = provider.api_key.take() else {
            continue;
        };
        if !cleared.contains(id) {
            secrets.insert(id.clone(), bind_provider_credential(provider, &key)?);
        }
    }
    for (&id, entry) in config.web_search.iter_mut().flat_map(|w| &mut w.providers) {
        let name = web_search_secret_key(id);
        let Some(key) = entry.api_key.take() else {
            continue;
        };
        if cleared.contains(&name) {
            continue;
        }
        let default = web_search_provider_meta(id).default_base_url;
        let service = Service {
            kind: ServiceKind::WebSearch,
            id: id.as_str(),
            base_url: entry.base_url.as_deref().unwrap_or(default),
            proxy: entry.proxy.as_deref(),
        };
        secrets.insert(name, bind_service_credential(service, &key));
    }
    for (id, entry) in config.images.iter_mut().flat_map(|i| &mut i.services) {
        let name = image_secret_key(id);
        let Some(key) = entry.api_key.take() else {
            continue;
        };
        if cleared.contains(&name) {
            continue;
        }
        let address = image_service_address(id, Some(entry));
        let proxy = entry.proxy.as_deref();
        let service = Service {
            kind: ServiceKind::Images,
            id,
            base_url: &address,
            proxy,
        };
        secrets.insert(name, bind_service_credential(service, &key));
    }
    for (id, server) in &mut config.mcp.servers {
        if let Some(stored) = take_mcp_secrets(server) {
            secrets.insert(mcp_secret_name(id), stored);
        }
    }
    Ok(secrets)
}
