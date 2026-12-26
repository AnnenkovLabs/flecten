//! Loading of external catalogs: memory and disk cache with a TTL, last known good on errors.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use fl_base::error::codes;
use fl_base::fs::write_atomic;
use fl_base::paths::project_paths;
use fl_base::time::{epoch_ms, now_ms};
use fl_base::{Abort, BoxFuture, Error, Result, task};
use fl_provider_wire::{
    HeaderValue, HttpErrors, HttpRequest, ProviderFetch, ProviderFetchOptions,
    create_provider_fetch,
};
use indexmap::IndexMap;

use crate::wanted::Wanted;

/// How long a fetched catalog counts as current.
pub const CACHE_TTL: Duration = Duration::from_secs(12 * 60 * 60);
const FETCH_TIMEOUT: Duration = Duration::from_secs(20);
/// A failed refresh is tried again this soon, without making every lookup wait for the network.
pub(crate) const RETRY_AFTER_FAILURE: Duration = Duration::from_secs(5 * 60);

/// One of the external catalogs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogSource {
    ModelsDev,
    AgentOne,
}

impl CatalogSource {
    /// The name in error texts.
    pub fn name(self) -> &'static str {
        match self {
            Self::ModelsDev => "models.dev",
            Self::AgentOne => "agent-one",
        }
    }
}

/// How one load differs from the usual one.
#[derive(Clone, Default)]
pub struct CatalogLoadOptions {
    pub url: Option<String>,
    pub fetch: Option<Arc<dyn ProviderFetch>>,
    pub ttl: Option<Duration>,
    /// The current time in epoch milliseconds.
    pub now: Option<i64>,
    pub force: bool,
    pub signal: Abort,
}

static ERRORS: Mutex<[Option<String>; 2]> = Mutex::new([None, None]);

/// The last load of this process. A catalog takes tens of megabytes, so it lives only while someone
/// uses it; the next one reads the disk cache again.
struct Loaded<T> {
    /// Its disk cache.
    path: PathBuf,
    value: Weak<T>,
    /// Set when the disk cache could not be written.
    _kept: Option<Arc<T>>,
    /// Since when it counts as current, in epoch milliseconds.
    at: i64,
}

pub(crate) struct Memo<T>(Mutex<Option<Loaded<T>>>);

impl<T> Memo<T> {
    pub(crate) const fn new() -> Self {
        Self(Mutex::new(None))
    }

    fn slot(&self) -> MutexGuard<'_, Option<Loaded<T>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub(crate) type Catalog<T> = IndexMap<String, T>;
type CacheText<T> = fn(&Catalog<T>) -> Result<String>;

pub(crate) struct SourceSpec<T: 'static> {
    pub source: CatalogSource,
    pub file: &'static str,
    pub url: &'static str,
    pub accept: &'static str,
    pub memo: &'static Memo<Catalog<T>>,
    /// Reads a fetched answer.
    pub parse: fn(&str) -> Result<Catalog<T>>,
    /// Reads the disk cache: everything, or only what can answer a lookup.
    pub parse_cache: fn(&str, Option<&Wanted>) -> Result<Catalog<T>>,
    /// What the disk cache keeps instead of the fetched text.
    pub cache: Option<CacheText<T>>,
}

pub(crate) fn catalog_error(source: CatalogSource, message: &str) -> Error {
    let name = source.name();
    Error::new(codes::PROVIDER_FAILED, format!("catalog {name}: {message}"))
}

/// Where the cache file `name` of a project lives.
pub fn cache_path(cwd: &Path, name: &str) -> PathBuf {
    project_paths(cwd).flecten.join("cache").join(name)
}

fn modified_ms(path: &Path) -> Option<i64> {
    std::fs::metadata(path)
        .and_then(|info| info.modified())
        .ok()
        .map(epoch_ms)
}

/// Cheap freshness check by mtime so background startup does not parse thousands of models.
pub fn is_cache_stale(cwd: &Path, name: &str) -> bool {
    is_cache_older_than(cwd, name, CACHE_TTL)
}

/// `is_cache_stale` with the lifetime the settings name.
pub fn is_cache_older_than(cwd: &Path, name: &str, ttl: Duration) -> bool {
    modified_ms(&cache_path(cwd, name)).is_none_or(|at| now_ms() - at > ttl.as_millis() as i64)
}

/// Parsing megabytes would hold up everything else on an async thread.
fn read_cache<T: Send + Sync + 'static>(
    spec: &'static SourceSpec<T>,
    path: &Path,
    wanted: Option<Arc<Wanted>>,
) -> BoxFuture<'static, Result<Catalog<T>>> {
    let path = path.to_owned();
    let read = move || (spec.parse_cache)(&std::fs::read_to_string(path)?, wanted.as_deref());
    task::blocking("catalog", Box::new(read))
}

async fn fetch_text<T>(spec: &SourceSpec<T>, options: &CatalogLoadOptions) -> Result<String> {
    let fetch = match &options.fetch {
        Some(fetch) => Arc::clone(fetch),
        None => create_provider_fetch(ProviderFetchOptions {
            http_errors: HttpErrors::Answer,
            ..Default::default()
        })?,
    };
    let mut request = HttpRequest::get(options.url.as_deref().unwrap_or(spec.url));
    request
        .headers
        .insert("accept", HeaderValue::from_static(spec.accept));
    let signal = options.signal.with_timeout(FETCH_TIMEOUT);
    let answer = async {
        let response = fetch.send(request, &signal).await?;
        if !response.is_ok() {
            let message = format!("HTTP {}", response.status);
            return Err(catalog_error(spec.source, &message));
        }
        response.text().await
    };
    answer.await
}

fn labelled(source: CatalogSource, error: Error) -> String {
    let prefix = format!("catalog {}: ", source.name());
    if error.message.starts_with(&prefix) {
        error.message
    } else {
        format!("{prefix}{}", error.message)
    }
}

/// Every model of a catalog. With `wanted`, a catalog on disk is read only for the models that can
/// answer the lookup.
pub(crate) async fn load_source<T: Send + Sync + 'static>(
    cwd: &Path,
    spec: &'static SourceSpec<T>,
    options: &CatalogLoadOptions,
    wanted: Option<Arc<Wanted>>,
) -> Arc<Catalog<T>> {
    let now = options.now.unwrap_or_else(now_ms);
    let ttl = options.ttl.unwrap_or(CACHE_TTL).as_millis() as i64;
    let path = cache_path(cwd, spec.file);
    let mut known = None;
    if !options.force
        && let Some(loaded) = spec.memo.slot().as_ref()
        && now - loaded.at <= ttl
    {
        if let Some(value) = loaded.value.upgrade() {
            return value;
        }
        known = (loaded.path == path).then_some(loaded.at);
    }

    let saved = modified_ms(&path);
    // A part must not pass for the whole catalog.
    let whole = |value: &Arc<Catalog<T>>| match wanted {
        Some(_) => Weak::new(),
        None => Arc::downgrade(value),
    };
    let remember = |value: Weak<Catalog<T>>, kept: Option<Arc<Catalog<T>>>, at: i64| {
        *spec.memo.slot() = Some(Loaded {
            path: path.clone(),
            value,
            _kept: kept,
            at,
        });
    };

    let mut error = None;
    let fresh = saved.filter(|saved| !options.force && now - saved <= ttl);
    if let Some(at) = known.or(fresh).filter(|_| saved.is_some()) {
        match read_cache(spec, &path, wanted.clone()).await {
            Ok(value) => {
                let value = Arc::new(value);
                if known.is_none() {
                    set_error(spec.source, None);
                }
                remember(whole(&value), None, at);
                return value;
            }
            Err(cause) => error = Some(labelled(spec.source, cause)),
        }
    }

    let fetched = fetch_text(spec, options)
        .await
        .and_then(|text| Ok(((spec.parse)(&text)?, text)));
    match fetched {
        Ok((parsed, text)) if !parsed.is_empty() => {
            set_error(spec.source, None);
            let value = Arc::new(parsed);
            let text = match spec.cache {
                Some(cache) => cache(&value),
                None => Ok(text),
            };
            let written = match text {
                Ok(text) => write_atomic(&path, text.into_bytes(), None, &options.signal).await,
                Err(error) => Err(error),
            };
            let kept = written.is_err().then(|| value.clone());
            remember(Arc::downgrade(&value), kept, now);
            return value;
        }
        Ok(_) => {
            error.get_or_insert_with(|| {
                labelled(spec.source, Error::internal("response contained no models"))
            });
        }
        Err(cause) => error = Some(labelled(spec.source, cause)),
    }
    set_error(spec.source, error);
    let last_good = match saved {
        Some(_) => read_cache(spec, &path, wanted.clone()).await.ok(),
        None => None,
    };
    let Some(value) = last_good.filter(|value| wanted.is_some() || !value.is_empty()) else {
        return Arc::default();
    };
    let value = Arc::new(value);
    let retry = now - ttl + (RETRY_AFTER_FAILURE.as_millis() as i64).min(ttl);
    remember(whole(&value), None, retry);
    value
}

fn set_error(source: CatalogSource, error: Option<String>) {
    ERRORS.lock().unwrap_or_else(PoisonError::into_inner)[source as usize] = error;
}

/// Forgets what was loaded and what failed.
pub fn reset_catalog_cache() {
    *crate::catalog::MEMO.slot() = None;
    *crate::agent_one::MEMO.slot() = None;
    *ERRORS.lock().unwrap_or_else(PoisonError::into_inner) = [None, None];
}

/// Why the last load of one catalog, or of any, failed.
pub fn catalog_last_error(source: Option<CatalogSource>) -> Option<String> {
    let errors = ERRORS.lock().unwrap_or_else(PoisonError::into_inner);
    match source {
        Some(source) => errors[source as usize].clone(),
        None => {
            let all: Vec<&str> = errors.iter().flatten().map(String::as_str).collect();
            (!all.is_empty()).then(|| all.join("; "))
        }
    }
}
