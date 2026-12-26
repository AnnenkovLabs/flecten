//! Answers about single models. The catalogs hold megabytes, so an answer is kept beside them and
//! the next start reads only that.

use std::collections::BTreeSet;
use std::iter::repeat_n;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::UNIX_EPOCH;

use fl_base::fs::write_atomic;
use fl_base::time::now_ms;
use fl_base::{Abort, BoxFuture, task};
use fl_config::ModelConfig;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::agent_one::load_agent_one_for;
use crate::catalog::{load_models_dev, load_models_dev_for};
use crate::identity::ModelIndex;
use crate::source::{CatalogLoadOptions, RETRY_AFTER_FAILURE, cache_path, is_cache_stale};
use crate::wanted::Wanted;

const MODELS_DEV: &str = "models-dev.json";
const AGENT_ONE: &str = "agent-one.json";

type Asked = (String, Option<String>);

/// When a catalog file was written, in nanoseconds, and its size.
type Stamp = Option<(u64, u64)>;

fn stamp(cwd: &Path, name: &str) -> Stamp {
    let info = std::fs::metadata(cache_path(cwd, name)).ok()?;
    let written = info.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some((written.as_nanos() as u64, info.len()))
}

/// The answers that the catalogs of these stamps gave.
// ponytail: a change of the matching rules within one version keeps old answers until the next refresh.
#[derive(Default, PartialEq, Serialize, Deserialize)]
struct Answers {
    version: String,
    models_dev: Stamp,
    agent_one: Stamp,
    models: IndexMap<String, Option<ModelConfig>>,
}

/// A digest, because an address can carry a password.
fn key((id, base_url): &Asked) -> String {
    let asked = format!("{} {id}", base_url.as_deref().unwrap_or_default());
    let digest = Sha256::digest(asked);
    digest[..16]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn answers_path(cwd: &Path) -> PathBuf {
    cache_path(cwd, "models-found.json")
}

impl Answers {
    fn empty(cwd: &Path) -> Self {
        Self {
            version: env!("CARGO_PKG_VERSION").to_owned(),
            models_dev: stamp(cwd, MODELS_DEV),
            agent_one: stamp(cwd, AGENT_ONE),
            models: IndexMap::new(),
        }
    }

    /// What was kept, unless a catalog changed since.
    fn read(cwd: &Path) -> Self {
        let now = Self::empty(cwd);
        let kept = std::fs::read(answers_path(cwd)).ok();
        let kept = kept.and_then(|text| serde_json::from_slice::<Self>(&text).ok());
        kept.filter(|kept| {
            kept.version == now.version
                && kept.models_dev == now.models_dev
                && kept.agent_one == now.agent_one
        })
        .unwrap_or(now)
    }

    /// The answer to every question, or none. Only a current catalog can say that it lacks a model.
    fn all(&self, asked: &[Asked], stale: bool) -> Option<Vec<Option<ModelConfig>>> {
        let known = asked
            .iter()
            .map(|asked| self.models.get(&key(asked)).cloned());
        known
            .map(|known| known.filter(|model| model.is_some() || !stale))
            .collect()
    }
}

/// Fetches old catalogs again without letting the lookup wait for the network.
fn refresh_later(cwd: &Path) {
    static LAST: AtomicI64 = AtomicI64::new(0);
    let (now, pause) = (now_ms(), RETRY_AFTER_FAILURE.as_millis() as i64);
    if now - LAST.swap(now, Ordering::SeqCst) < pause {
        return;
    }
    let cwd = cwd.to_owned();
    let refresh = async move {
        load_models_dev(&cwd, CatalogLoadOptions::default()).await;
        answer_again(&cwd).await;
    };
    task::spawn("catalog refresh", Box::pin(refresh));
}

/// What this process asked, with the project it asked for.
static ASKED: Mutex<BTreeSet<(PathBuf, Vec<Asked>)>> = Mutex::new(BTreeSet::new());

/// Asks the same of a catalog that was just fetched, so the next start does not have to read it.
pub(crate) async fn answer_again(cwd: &Path) {
    let asked: Vec<_> = {
        let asked = ASKED.lock().unwrap_or_else(PoisonError::into_inner);
        asked
            .iter()
            .filter(|(place, _)| place == cwd)
            .map(|(_, asked)| asked.clone())
            .collect()
    };
    for asked in asked {
        answer(cwd, &asked).await;
    }
}

async fn search(cwd: &Path, asked: &[Asked]) -> Vec<Option<ModelConfig>> {
    let mut found: Vec<Option<ModelConfig>> = repeat_n(None, asked.len()).collect();
    let wanted = Arc::new(Wanted::new(asked.iter().map(|(id, _)| id.as_str())));
    let catalog = load_models_dev_for(cwd, wanted.clone()).await;
    let index = ModelIndex::of_catalog(&catalog);
    for (found, (id, base_url)) in found.iter_mut().zip(asked) {
        *found = index.find(id, base_url.as_deref());
    }
    if found.iter().all(Option::is_some) {
        return found;
    }
    let fallback = load_agent_one_for(cwd, wanted).await;
    let index = ModelIndex::of_models(&fallback);
    for (found, (id, _)) in found.iter_mut().zip(asked) {
        if found.is_none() {
            *found = index.find_fallback(id);
        }
    }
    found
}

/// What the catalogs know about a model, preferring the provider at `base_url`.
pub fn find_catalog_model(
    cwd: &Path,
    model_id: &str,
    base_url: Option<&str>,
) -> BoxFuture<'static, Option<ModelConfig>> {
    let asked = (model_id.to_owned(), base_url.map(str::to_owned));
    let found = find_catalog_models(cwd, vec![asked]);
    Box::pin(async move { found.await.pop().flatten() })
}

/// `find_catalog_model` for many models, each with its base URL, in one reading of the catalogs.
pub fn find_catalog_models(
    cwd: &Path,
    asked: Vec<Asked>,
) -> BoxFuture<'static, Vec<Option<ModelConfig>>> {
    let cwd = cwd.to_owned();
    Box::pin(async move {
        if asked.is_empty() {
            return Vec::new();
        }
        let found = answer(&cwd, &asked).await;
        ASKED
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert((cwd, asked));
        found
    })
}

async fn answer(cwd: &Path, asked: &[Asked]) -> Vec<Option<ModelConfig>> {
    let old = is_cache_stale(cwd, MODELS_DEV);
    let stale = old || is_cache_stale(cwd, AGENT_ONE);
    if let Some(known) = Answers::read(cwd).all(asked, stale) {
        if old {
            refresh_later(cwd);
        }
        return known;
    }
    let found = search(cwd, asked).await;
    // Read again: the search may have fetched a newer catalog.
    let mut answers = Answers::read(cwd);
    if answers.models_dev.is_some() {
        answers
            .models
            .extend(asked.iter().map(key).zip(found.iter().cloned()));
        if let Ok(text) = serde_json::to_vec(&answers) {
            // Without the file the next lookup only takes longer.
            write_atomic(&answers_path(cwd), text, None, &Abort::new())
                .await
                .ok();
        }
    }
    found
}
