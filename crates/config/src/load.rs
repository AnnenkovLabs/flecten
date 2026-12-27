//! Reading the settings, with secrets and environment overrides laid on top.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use fl_base::fs::FileLock;
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_proto::image_generation::{image_secret_key, image_service_address};
use fl_proto::web_search::{
    WebSearchConfig, WebSearchProviderId, web_search_provider_meta, web_search_secret_key,
};
use serde_json::Value;

use crate::credential::{Service, ServiceKind, read_provider_credential, read_service_credential};
use crate::data_directory::migrate_data_directory;
use crate::env_overlay::{EnvOverlay, LoadEnv};
use crate::mcp_secrets::{has_mcp_secrets, mcp_secret_name, restore_mcp_secrets};
use crate::path::{profile_path, project_config_path};
use crate::schema::HarnessConfig;
use crate::secrets::Secrets;
use crate::select::{infer_provider, provider_config};

/// The migrated JSON of a settings file; `None` when there is no file.
pub(crate) fn read_json(path: &Path) -> Result<Option<Value>> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(Error::file("read", path, error)),
    };
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let value = serde_json::from_str(text)
        .map_err(|e| Error::invalid(format!("cannot parse {}", path.display())).with_source(e))?;
    Ok(Some(crate::migrate::migrate_config(value)))
}

pub(crate) fn parse_file(path: &Path, input: &Value) -> Result<HarnessConfig> {
    crate::parse::parse(input)
        .map_err(|reason| Error::invalid(format!("invalid {}: {reason}", path.display())))
}

/// Loads the settings for `cwd`, importing them into the profile on first use.
pub fn load_config(
    cwd: &Path,
    explicit: Option<&Path>,
) -> BoxFuture<'static, Result<HarnessConfig>> {
    load_config_with(cwd, explicit, LoadEnv::current())
}

/// `load_config` under another environment.
pub fn load_config_with(
    cwd: &Path,
    explicit: Option<&Path>,
    env: LoadEnv,
) -> BoxFuture<'static, Result<HarnessConfig>> {
    let cwd = cwd.to_owned();
    let explicit = explicit.map(Path::to_owned);
    Box::pin(async move {
        migrate_data_directory(&cwd)?;
        let Some(profile) = profile_path(explicit.as_deref(), &env) else {
            return load_file(cwd, explicit, env, true).await;
        };
        let directory = profile.parent().map(Path::to_owned).unwrap_or_default();
        migrate_data_directory(&directory)?;
        if !profile.exists() {
            let mut lock = profile.clone().into_os_string();
            lock.push(".lock");
            let _lock = FileLock::acquire(&PathBuf::from(lock), &Abort::new()).await?;
            if !profile.exists() {
                // Existing settings are imported once; project files never override the profile.
                let existing = load_file(cwd, None, env.clone(), false).await?;
                let abort = Abort::new();
                crate::save::write_config(&directory, existing, Vec::new(), &profile, &abort)
                    .await?;
            }
        }
        load_file(directory, Some(profile), env, true).await
    })
}

fn load_file(
    cwd: PathBuf,
    explicit: Option<PathBuf>,
    env: LoadEnv,
    environment: bool,
) -> BoxFuture<'static, Result<HarnessConfig>> {
    Box::pin(async move {
        let path = project_config_path(&cwd, explicit.as_deref(), &env);
        let input = match read_json(&path)? {
            Some(input) => input,
            None if explicit.is_some() || env.config.is_some() => {
                return Err(Error::invalid(format!(
                    "config not found: {}",
                    path.display()
                )));
            }
            None => serde_json::json!({}),
        };
        let mut config = parse_file(&path, &input)?;
        let keys = env.provider_keys.clone();
        let env = if environment { env } else { LoadEnv::default() };
        let named = input.get("provider").is_some_and(Value::is_string);
        let inferred = (env.provider.is_none() && (env.model.is_some() || !named))
            .then(|| infer_provider(env.model.as_deref().unwrap_or(&config.model)))
            .flatten();
        EnvOverlay::apply(&mut config, &env, inferred.map(str::to_owned));
        let secrets = crate::secrets::load_secrets(&cwd, secret_names(&config)).await;
        attach(&mut config, &secrets);
        if !config.providers.is_empty() {
            provider_config(&config, &config.provider)?;
        }
        crate::defaults::drop_unused(&mut config, &keys);
        Ok(config)
    })
}

fn secret_names(config: &HarnessConfig) -> Vec<String> {
    let mut names: Vec<String> = config.providers.keys().cloned().collect();
    names.extend(
        WebSearchProviderId::ALL
            .iter()
            .map(|&id| web_search_secret_key(id)),
    );
    let images = config.images.iter().flat_map(|i| i.services.keys());
    names.extend(images.map(|id| image_secret_key(id)));
    let servers = config
        .mcp
        .servers
        .iter()
        .filter(|(_, server)| has_mcp_secrets(server));
    names.extend(servers.map(|(id, _)| mcp_secret_name(id)));
    names
}

fn attach(config: &mut HarnessConfig, secrets: &Secrets) {
    let stored = |name: &str| secrets.get(name).map(String::as_str);
    for (id, provider) in &mut config.providers {
        if provider.api_key.is_none() {
            provider.api_key = read_provider_credential(provider, stored(id));
        }
    }
    for &id in WebSearchProviderId::ALL {
        let entry = config
            .web_search
            .as_ref()
            .and_then(|w| w.providers.get(&id));
        if entry.is_some_and(|e| e.api_key.is_some()) {
            continue;
        }
        let service = Service {
            kind: ServiceKind::WebSearch,
            id: id.as_str(),
            base_url: entry
                .and_then(|e| e.base_url.as_deref())
                .unwrap_or(web_search_provider_meta(id).default_base_url),
            proxy: entry.and_then(|e| e.proxy.as_deref()),
        };
        let secret = stored(&web_search_secret_key(id));
        let Some(key) = read_service_credential(service, secret) else {
            continue;
        };
        let search = config
            .web_search
            .get_or_insert_with(WebSearchConfig::default);
        search.providers.entry(id).or_default().api_key = Some(key);
    }
    for (id, entry) in config.images.iter_mut().flat_map(|i| &mut i.services) {
        if entry.api_key.is_some() {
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
        entry.api_key = read_service_credential(service, stored(&image_secret_key(id)));
    }
    for (id, server) in &mut config.mcp.servers {
        restore_mcp_secrets(server, stored(&mcp_secret_name(id)));
    }
}
