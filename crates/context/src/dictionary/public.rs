//! The public dictionary: bundled definitions, refreshed from the repository and cached on disk.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use fl_base::fs::{read_bounded, write_atomic};
use fl_base::paths::project_paths;
use fl_base::{Abort, BoxFuture, Result, codes, task, time, utf16};
use fl_proto::Validate;
use fl_proto::dictionary::{
    DictionaryCategory, DictionaryIndex, DictionaryRecord, DictionarySnapshot, DictionarySource,
};
use futures_util::FutureExt;
use futures_util::future::Shared;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::catalog::{BUNDLED, FILE_LIMIT, category, download, invalid, validate_categories};

/// Where people read the public definitions.
pub const DICTIONARY_PUBLIC_SOURCE: &str =
    "https://github.com/AnnenkovLabs/flecten/tree/main/crates/context/src/dictionary/data";
const RAW_SOURCE: &str = "https://raw.githubusercontent.com/AnnenkovLabs/flecten/main/crates/context/src/dictionary/data/";
const CACHE_LIMIT: usize = 4 * 1024 * 1024;
const TTL_MS: i64 = 24 * 60 * 60 * 1000;
const TIMEOUT: Duration = Duration::from_secs(15);

/// Downloads a URL of at most the given bytes.
pub type DictionaryFetch =
    Arc<dyn Fn(String, usize) -> BoxFuture<'static, Result<Vec<u8>>> + Send + Sync>;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Cache {
    schema_version: u64,
    synced_at: String,
    categories: Vec<DictionaryCategory>,
}

#[derive(Default)]
struct State {
    /// Nothing until a cache or a refresh replaces the bundled definitions.
    categories: Option<Vec<DictionaryCategory>>,
    synced_at: Option<String>,
    error: Option<String>,
    attempted_at: i64,
}

type Pending = Shared<BoxFuture<'static, Result<DictionarySnapshot>>>;

struct Inner {
    path: PathBuf,
    fetch: DictionaryFetch,
    state: Mutex<State>,
    pending: Mutex<Option<Pending>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A complete validated snapshot is published only after every category succeeds.
#[derive(Clone)]
pub struct PublicDictionary(Arc<Inner>);

impl PublicDictionary {
    /// The dictionary cached in the state folder of `cwd`, refreshed over HTTPS.
    pub fn new(cwd: &Path) -> Self {
        Self::with_fetch(cwd, Arc::new(|url, limit| Box::pin(download(url, limit))))
    }

    /// `new` with another way to download.
    pub fn with_fetch(cwd: &Path, fetch: DictionaryFetch) -> Self {
        Self(Arc::new(Inner {
            path: project_paths(cwd)
                .flecten
                .join("dictionary")
                .join("public.json"),
            fetch,
            state: Mutex::default(),
            pending: Mutex::default(),
        }))
    }

    /// The definitions in force now.
    pub fn snapshot(&self) -> DictionarySnapshot {
        self.0.snapshot()
    }

    /// Reads the cache; a broken one leaves the bundled definitions and says so.
    pub fn load(&self) -> BoxFuture<'static, DictionarySnapshot> {
        let inner = self.0.clone();
        let read = task::blocking(
            "load dictionary",
            Box::new(move || {
                inner.load();
                Ok(inner.snapshot())
            }),
        );
        let inner = self.0.clone();
        Box::pin(async move { read.await.unwrap_or_else(|_| inner.snapshot()) })
    }

    /// Refreshes once a day.
    pub fn refresh_if_stale(
        &self,
        abort: &Abort,
    ) -> BoxFuture<'static, Result<DictionarySnapshot>> {
        let last = {
            let state = lock(&self.0.state);
            let synced = state.synced_at.as_deref().and_then(time::parse_iso);
            state.attempted_at.max(synced.unwrap_or(0))
        };
        if time::now_ms() - last < TTL_MS {
            let snapshot = self.snapshot();
            return Box::pin(std::future::ready(Ok(snapshot)));
        }
        self.sync_public(abort)
    }

    /// Downloads every category now; a refresh already on its way is shared.
    pub fn sync_public(&self, abort: &Abort) -> BoxFuture<'static, Result<DictionarySnapshot>> {
        let mut pending = lock(&self.0.pending);
        if let Some(running) = pending.as_ref() {
            return Box::pin(running.clone());
        }
        let inner = self.0.clone();
        let abort = abort.clone();
        let running = task::detached(
            "refresh dictionary",
            Box::pin(async move {
                let result = inner.sync(&abort).await;
                *lock(&inner.pending) = None;
                result
            }),
        )
        .shared();
        *pending = Some(running.clone());
        Box::pin(running)
    }
}

impl Inner {
    fn snapshot(&self) -> DictionarySnapshot {
        let state = lock(&self.state);
        let current = state.categories.as_deref().unwrap_or_default();
        let mut slots = std::collections::HashMap::new();
        let mut entries: Vec<DictionaryRecord> = Vec::new();
        for entry in BUNDLED.iter().chain(current).flat_map(|c| &c.entries) {
            let record = DictionaryRecord {
                source: Some(DictionarySource::Public),
                ..entry.clone()
            };
            match slots.get(&entry.id) {
                Some(&slot) => entries[slot] = record,
                None => {
                    slots.insert(&entry.id, entries.len());
                    entries.push(record);
                }
            }
        }
        DictionarySnapshot {
            entries,
            public_source: DICTIONARY_PUBLIC_SOURCE.to_owned(),
            synced_at: state.synced_at.clone(),
            error: state.error.clone(),
        }
    }

    fn read_cache(&self) -> Result<Cache> {
        let bytes = read_bounded(&self.path, CACHE_LIMIT as u64)?;
        let mut cache: Cache = fl_base::json::from_slice(&bytes)?;
        if cache.schema_version != 1
            || !time::is_utc_datetime(&cache.synced_at)
            || cache.categories.len() > 40
        {
            return Err(invalid("Invalid dictionary cache"));
        }
        cache.categories = cache
            .categories
            .into_iter()
            .map(category)
            .collect::<Result<_>>()?;
        validate_categories(&cache.categories)?;
        Ok(cache)
    }

    fn load(&self) {
        let cache = self.read_cache();
        let mut state = lock(&self.state);
        match cache {
            Ok(cache) => {
                state.categories = Some(cache.categories);
                state.synced_at = Some(cache.synced_at);
                state.error = None;
            }
            Err(error) if error.code == codes::NOT_FOUND => {}
            Err(_) => {
                state.error = Some(
                    "The public dictionary cache could not be read. Refresh it to restore the latest definitions."
                        .to_owned(),
                );
            }
        }
    }

    async fn json(&self, name: &str, abort: &Abort) -> Result<Value> {
        let url = format!("{RAW_SOURCE}{name}");
        let bytes = fl_base::abortable((self.fetch)(url, FILE_LIMIT), abort).await?;
        if bytes.len() > FILE_LIMIT {
            return Err(invalid("Dictionary category exceeds 512 KiB"));
        }
        Ok(fl_base::json::from_slice(&bytes)?)
    }

    async fn download_all(&self, abort: &Abort) -> Result<()> {
        let mut manifest: DictionaryIndex =
            fl_base::json::from_value(self.json("index.json", abort).await?)?;
        manifest.validate("").map_err(invalid)?;
        let mut categories = Vec::new();
        for name in &manifest.categories {
            let value = self.json(name, abort).await?;
            categories.push(category(fl_base::json::from_value(value)?)?);
        }
        validate_categories(&categories)?;
        let cache = Cache {
            schema_version: 1,
            synced_at: time::now_iso(),
            categories,
        };
        let data = serde_json::to_vec(&cache)?;
        if data.len() > CACHE_LIMIT {
            return Err(invalid("Dictionary snapshot exceeds 4 MiB"));
        }
        write_atomic(&self.path, data, Some(0o600), abort).await?;
        let mut state = lock(&self.state);
        state.categories = Some(cache.categories);
        state.synced_at = Some(cache.synced_at);
        state.error = None;
        Ok(())
    }

    async fn sync(&self, abort: &Abort) -> Result<DictionarySnapshot> {
        lock(&self.state).attempted_at = time::now_ms();
        if let Err(error) = self.download_all(&abort.with_timeout(TIMEOUT)).await {
            abort.check()?;
            let message = utf16::head(&error.message, 500);
            lock(&self.state).error = Some(format!(
                "Public dictionary refresh failed: {message}. Retry the refresh; saved definitions remain available."
            ));
        }
        Ok(self.snapshot())
    }
}
