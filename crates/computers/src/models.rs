//! The connected models of this profile, to tell a computer that added this one.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use fl_base::BoxFuture;
use fl_config::{CONFIG_FILE, LoadEnv, connected_models, load_config_with};

use crate::util::lock;

/// Models as `provider/model`, nothing while the profile has no settings or cannot be read.
pub type ModelList = Arc<dyn Fn() -> BoxFuture<'static, Option<Vec<String>>> + Send + Sync>;

type Read = Option<(SystemTime, Option<Vec<String>>)>;

/// Reads the settings again when their file changes.
pub fn profile_models(
    profile: &Path,
    config: Option<PathBuf>,
    env: impl Fn() -> LoadEnv + Send + Sync + 'static,
) -> ModelList {
    let profile = profile.to_owned();
    let path = config.unwrap_or_else(|| profile.join(CONFIG_FILE));
    let cache: Arc<Mutex<Read>> = Arc::default();
    let env = Arc::new(env);
    Arc::new(move || {
        let (profile, path) = (profile.clone(), path.clone());
        let (cache, env) = (Arc::clone(&cache), Arc::clone(&env));
        Box::pin(async move {
            let changed = tokio::fs::metadata(&path).await.ok()?.modified().ok()?;
            if let Some((at, models)) = &*lock(&cache)
                && *at == changed
            {
                return models.clone();
            }
            let loaded = load_config_with(&profile, Some(&path), env()).await;
            let models = loaded.ok().map(|config| {
                connected_models(&config)
                    .into_iter()
                    .take(5000)
                    .map(|model| format!("{}/{}", model.provider, model.model))
                    .collect::<Vec<_>>()
            });
            *lock(&cache) = Some((changed, models.clone()));
            models
        })
    })
}
