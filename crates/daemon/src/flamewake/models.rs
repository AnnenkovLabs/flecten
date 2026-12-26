//! The connected models of the profile, as Flamewake may think with them.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use fl_app::daemon::{chatgpt_signed_in, open_chatgpt};
use fl_base::Abort;
use fl_config::{CONFIG_FILE, HarnessConfig, LoadEnv, SignIn, connected_models, load_config_with};
use fl_ports::ModelProvider;
use fl_proto::model_name::format_model_name;
use fl_proto::vision::can_describe_images;
use fl_proto_services::flamewake::{FlamewakeDaemonAsk, FlamewakeListedModel, FlamewakeTell};

pub(super) type Teller = Arc<dyn Fn(FlamewakeDaemonAsk) + Send + Sync>;
pub(super) type Providers = HashMap<(String, String), Arc<dyn ModelProvider>>;

/// The settings as they were last read, with the providers made from them.
pub(super) struct Loaded {
    changed: SystemTime,
    pub config: HarnessConfig,
    pub providers: Mutex<Providers>,
}

pub(crate) struct Models {
    profile: PathBuf,
    path: PathBuf,
    env: Arc<HashMap<OsString, OsString>>,
    pub(super) requests: Mutex<HashMap<String, Abort>>,
    pub(super) cached: tokio::sync::Mutex<Option<Arc<Loaded>>>,
    pub(super) send: Teller,
}

impl Models {
    pub fn new(profile: PathBuf, env: &HashMap<OsString, OsString>, send: Teller) -> Arc<Self> {
        let named = env.get(std::ffi::OsStr::new("FLECTEN_CONFIG"));
        let named = named
            .map(|path| path.to_string_lossy().trim().to_owned())
            .filter(|path| !path.is_empty());
        Arc::new(Self {
            path: named.map_or_else(|| profile.join(CONFIG_FILE), PathBuf::from),
            profile,
            env: Arc::new(env.clone()),
            requests: Mutex::default(),
            cached: tokio::sync::Mutex::default(),
            send,
        })
    }

    /// The settings, read again when the file changed or `fresh` is asked.
    pub(super) async fn config(&self, fresh: bool) -> Option<Arc<Loaded>> {
        let mut cached = self.cached.lock().await;
        let changed = tokio::fs::metadata(&self.path)
            .await
            .and_then(|file| file.modified())
            .ok();
        if !fresh
            && let Some(loaded) = &*cached
            && Some(loaded.changed) == changed
        {
            return Some(Arc::clone(loaded));
        }
        *cached = None;
        let changed = changed?;
        let env = LoadEnv::read(&|name| {
            let value = self.env.get(std::ffi::OsStr::new(name))?;
            Some(value.to_string_lossy().into_owned())
        });
        let config = load_config_with(&self.profile, Some(&self.path), env)
            .await
            .ok()?;
        let signs_in = config
            .providers
            .values()
            .any(|entry| entry.sign_in == Some(SignIn::Chatgpt));
        if signs_in {
            open_chatgpt(&self.profile).await;
        }
        let loaded = Arc::new(Loaded {
            changed,
            config,
            providers: Mutex::default(),
        });
        *cached = Some(Arc::clone(&loaded));
        Some(loaded)
    }

    /// The models that can see pictures, for the page.
    pub async fn list(&self) -> FlamewakeTell {
        let mut items = Vec::new();
        if let Some(loaded) = self.config(true).await {
            let config = &loaded.config;
            for found in connected_models(config) {
                let definition = &found.definition;
                let Some(entry) = config.providers.get(&found.provider) else {
                    continue;
                };
                let modalities = definition.modalities.as_ref();
                let input = modalities.and_then(|m| m.input.as_deref());
                let output = modalities.and_then(|m| m.output.as_deref());
                let sees = can_describe_images(definition.vision, input, output);
                let signed_out = entry.sign_in.is_some() && !chatgpt_signed_in();
                if !sees || signed_out {
                    continue;
                }
                items.push(FlamewakeListedModel {
                    provider_name: entry
                        .name
                        .clone()
                        .unwrap_or_else(|| format_model_name(&found.provider)),
                    name: definition
                        .name
                        .clone()
                        .unwrap_or_else(|| format_model_name(&found.model)),
                    priced: definition.cost.is_some() && entry.sign_in.is_none(),
                    provider: found.provider,
                    model: found.model,
                });
            }
        }
        FlamewakeTell::Models { items }
    }

    pub fn unthink(&self, id: &str) {
        let requests = self.requests.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(abort) = requests.get(id) {
            abort.cancel();
        }
    }

    pub fn stop(&self) {
        let requests = self.requests.lock().unwrap_or_else(PoisonError::into_inner);
        requests.values().for_each(Abort::cancel);
    }
}
