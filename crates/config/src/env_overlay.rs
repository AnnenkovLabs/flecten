//! Settings that the environment replaces for one process and that never reach the file.

use fl_base::env::product_from;
use fl_proto::reasoning_effort::ReasoningEffort;

use crate::schema::{HarnessConfig, ProviderConfig};

/// The `FLECTEN_*` variables that steer loading.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LoadEnv {
    pub config: Option<String>,
    pub profile: Option<String>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub base_url: Option<String>,
    pub api_key: Option<String>,
    pub reasoning: Option<String>,
    /// The variables with a key of a shipped provider, such as `OPENAI_API_KEY`.
    pub provider_keys: Vec<String>,
}

impl LoadEnv {
    /// The variables of this process.
    pub fn current() -> LoadEnv {
        LoadEnv::read(&|name| std::env::var(name).ok())
    }

    /// The variables of another environment.
    pub fn read(variables: &dyn Fn(&str) -> Option<String>) -> LoadEnv {
        let get = |suffix| {
            let value = product_from(suffix, variables)?;
            let value = fl_base::strings::trim(&value);
            (!value.is_empty()).then(|| value.to_owned())
        };
        LoadEnv {
            config: get("CONFIG"),
            profile: get("PROFILE"),
            provider: get("PROVIDER"),
            model: get("MODEL"),
            base_url: get("BASE_URL"),
            api_key: get("API_KEY"),
            reasoning: get("REASONING"),
            provider_keys: crate::defaults::builtin_providers()
                .into_values()
                .filter_map(|provider| provider.api_key_env)
                .filter(|name| variables(name).is_some_and(|key| !key.is_empty()))
                .collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct KeyOverride {
    provider: String,
    applied: String,
    file_key: Option<String>,
    file_key_env: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
struct UrlOverride {
    provider: String,
    applied: String,
    /// Nothing when the entry exists only because of the override.
    file: Option<String>,
}

/// What the environment changed, with the value the file had.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EnvOverlay {
    /// Applied and file (provider, model).
    model: Option<((String, String), (String, String))>,
    reasoning: Option<(ReasoningEffort, Option<ReasoningEffort>)>,
    base_url: Option<UrlOverride>,
    api_key: Option<KeyOverride>,
}

impl EnvOverlay {
    /// Applies the overrides; `inferred` is the provider guessed from the model.
    pub(crate) fn apply(config: &mut HarnessConfig, env: &LoadEnv, inferred: Option<String>) {
        let mut overlay = EnvOverlay::default();
        let file = (config.provider.clone(), config.model.clone());
        if let Some(provider) = env.provider.clone().or(inferred) {
            config.provider = provider;
        }
        if let Some(model) = &env.model {
            config.model = model.clone();
        }
        // A provider inferred from the file's own model is not an override.
        if env.provider.is_some() || env.model.is_some() {
            overlay.model = Some(((config.provider.clone(), config.model.clone()), file));
        }
        if let Some(effort) = env
            .reasoning
            .as_deref()
            .and_then(ReasoningEffort::from_name)
        {
            overlay.reasoning = Some((effort, config.reasoning.replace(effort)));
        }
        if let Some(url) = &env.base_url {
            let provider = config.provider.clone();
            let file = match config.providers.get_mut(&provider) {
                Some(entry) => Some(std::mem::replace(&mut entry.base_url, url.clone())),
                None => {
                    let entry = ProviderConfig {
                        base_url: url.clone(),
                        ..Default::default()
                    };
                    config.providers.insert(provider.clone(), entry);
                    None
                }
            };
            overlay.base_url = Some(UrlOverride {
                provider,
                applied: url.clone(),
                file,
            });
        }
        if let Some(key) = &env.api_key
            && let Some(entry) = config.providers.get_mut(&config.provider)
        {
            overlay.api_key = Some(KeyOverride {
                provider: config.provider.clone(),
                applied: key.clone(),
                file_key: entry.api_key.replace(key.clone()),
                file_key_env: entry.api_key_env.take(),
            });
        }
        config.env = overlay;
    }

    /// Puts back the file's values wherever the settings still hold the override.
    pub(crate) fn revert(self, config: &mut HarnessConfig) {
        if let Some(key) = self.api_key
            && let Some(entry) = config.providers.get_mut(&key.provider)
            && entry.api_key.as_ref() == Some(&key.applied)
        {
            entry.api_key = key.file_key;
            entry.api_key_env = key.file_key_env;
        }
        if let Some(url) = self.base_url
            && let Some(entry) = config.providers.get_mut(&url.provider)
            && entry.base_url == url.applied
        {
            match url.file {
                Some(file) => entry.base_url = file,
                None => {
                    config.providers.shift_remove(&url.provider);
                }
            }
        }
        if let Some((applied, file)) = self.model
            && (&config.provider, &config.model) == (&applied.0, &applied.1)
        {
            (config.provider, config.model) = file;
        }
        if let Some((applied, file)) = self.reasoning
            && config.reasoning == Some(applied)
        {
            config.reasoning = file;
        }
    }
}
