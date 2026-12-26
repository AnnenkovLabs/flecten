use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use fl_base::{Abort, BoxFuture, Error, Result};
use fl_config::{HarnessConfig, ProviderConfig};
use fl_events::event::ErrorEvent;
use fl_events::{Event, EventKind};
use fl_ports::ConfigHost;
use fl_provider_catalog::{is_cache_older_than, sync_catalog};
use futures_util::FutureExt;
use futures_util::future::Shared;
use tokio::task::JoinHandle;

use crate::model_listing::{api_key, listed_models};
use crate::refresh_merge::apply_refresh;
use crate::{config_secrets, provider_secrets, redact_secrets};

const HOUR: Duration = Duration::from_secs(60 * 60);
const STARTUP_CATALOG_DELAY: Duration = Duration::from_secs(5);

/// Takes the error events of failed refreshes, for the diagnostics log.
pub type RefreshReport = Arc<dyn Fn(Event) + Send + Sync>;

type Run = Shared<BoxFuture<'static, ()>>;

struct Inner {
    cwd: PathBuf,
    host: Arc<dyn ConfigHost>,
    on_refresh: Arc<dyn Fn() + Send + Sync>,
    report: RefreshReport,
    closed: AtomicBool,
    stop: Abort,
    pending: Mutex<Option<Run>>,
}

impl Inner {
    fn closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    fn failure(&self, error: &Error, provider: Option<&ProviderConfig>) {
        let mut secrets = config_secrets(&self.host.config());
        secrets.extend(provider.map(provider_secrets).unwrap_or_default());
        let event = ErrorEvent {
            code: "provider_refresh_failed".to_owned(),
            message: redact_secrets(&error.message, &secrets),
            ..ErrorEvent::default()
        };
        (self.report)(Event::new("", EventKind::Error(Box::new(event))));
    }

    /// Lets the network go when the service closes: a slow server must not hold up its end.
    async fn unless_closed<T>(&self, work: impl Future<Output = T>) -> Option<T> {
        tokio::select! {
            _ = self.stop.cancelled() => None,
            done = work => Some(done),
        }
    }

    async fn refresh_provider(&self, id: &str, started: &ProviderConfig) -> Result<()> {
        let key = api_key(id, started).await?;
        let listing = listed_models(&self.cwd, started, key, Some(started.protocol));
        let Some(listed) = self.unless_closed(listing).await else {
            return Ok(());
        };
        let listed = listed?;
        let (models, urls) = (listed.models, listed.urls);
        if models.is_empty() {
            return Err(Error::invalid(format!(
                "Provider {id} returned no models; saved models were kept."
            )));
        }
        if self.closed() {
            return Ok(());
        }
        let changed = Arc::new(AtomicBool::new(false));
        let change = {
            let (id, started, changed) = (id.to_owned(), started.clone(), changed.clone());
            move |current: &HarnessConfig| {
                let next = apply_refresh(current, &id, &started, &models, urls);
                changed.store(next.is_some(), Ordering::SeqCst);
                Ok(next.unwrap_or_else(|| current.clone()))
            }
        };
        self.host.commit(Box::new(change), Vec::new()).await?;
        if changed.load(Ordering::SeqCst) && !self.closed() {
            (self.on_refresh)();
        }
        Ok(())
    }

    async fn run(&self) {
        let config = self.host.config();
        let providers: Vec<(&String, &ProviderConfig)> = config
            .providers
            .iter()
            .filter(|(_, p)| p.model_auto_refresh.as_ref().is_some_and(|m| m.enabled))
            .collect();
        if providers.is_empty() {
            return;
        }
        self.unless_closed(sync_catalog(&self.cwd)).await;
        for (id, provider) in providers {
            if self.closed() {
                break;
            }
            if let Err(error) = self.refresh_provider(id, provider).await {
                self.failure(&error, Some(provider));
            }
        }
    }
}

fn refresh(inner: &Arc<Inner>) -> Run {
    let mut pending = inner.pending.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(run) = pending.as_ref() {
        return run.clone();
    }
    if inner.closed() {
        return async {}.boxed().shared();
    }
    let owner = inner.clone();
    let task = fl_base::task::spawn(
        "provider refresh",
        Box::pin(async move {
            owner.run().await;
            let mut pending = owner.pending.lock().unwrap_or_else(PoisonError::into_inner);
            *pending = None;
        }),
    );
    let run = task.map(|_| ()).boxed().shared();
    *pending = Some(run.clone());
    run
}

/// Waits `after`; false when the service closed first.
async fn due(stop: &Abort, after: Duration) -> bool {
    tokio::select! {
        _ = stop.cancelled() => false,
        () = tokio::time::sleep(after) => true,
    }
}

/// The service owns both timers; the hourly refresh reads saved settings and never probes a model.
pub struct ProviderAutoRefresh {
    inner: Arc<Inner>,
    timers: Mutex<Vec<JoinHandle<()>>>,
}

impl ProviderAutoRefresh {
    /// Starts the timers; must be called inside a tokio runtime.
    pub fn new(
        cwd: &Path,
        host: Arc<dyn ConfigHost>,
        on_refresh: Arc<dyn Fn() + Send + Sync>,
        report: RefreshReport,
    ) -> Self {
        let inner = Arc::new(Inner {
            cwd: cwd.to_owned(),
            host,
            on_refresh,
            report,
            closed: AtomicBool::new(false),
            stop: Abort::new(),
            pending: Mutex::new(None),
        });
        let catalog = inner.host.config().catalog;
        let ttl = Duration::from_millis(catalog.ttl_ms);
        let providers = {
            let inner = inner.clone();
            async move {
                while due(&inner.stop, HOUR).await {
                    refresh(&inner).await;
                }
            }
        };
        let periodic = {
            let inner = inner.clone();
            async move {
                while due(&inner.stop, ttl.max(HOUR)).await {
                    if inner.host.config().catalog.auto_refresh {
                        inner.unless_closed(sync_catalog(&inner.cwd)).await;
                    }
                }
            }
        };
        // Deferred, and only a look at the file's age, so a launch never parses the catalog.
        let startup = {
            let inner = inner.clone();
            async move {
                if due(&inner.stop, STARTUP_CATALOG_DELAY).await
                    && inner.host.config().catalog.auto_refresh
                    && is_cache_older_than(&inner.cwd, "models-dev.json", ttl)
                {
                    inner.unless_closed(sync_catalog(&inner.cwd)).await;
                }
            }
        };
        let timers = vec![
            tokio::spawn(providers),
            tokio::spawn(periodic),
            tokio::spawn(startup),
        ];
        Self {
            inner,
            timers: Mutex::new(timers),
        }
    }

    /// Refreshes every provider that asks for it; joins the refresh already running.
    pub fn refresh(&self) -> BoxFuture<'static, ()> {
        refresh(&self.inner).boxed()
    }

    /// Stops the timers and what they load; a change of the settings that began is finished.
    pub async fn dispose(&self) {
        self.inner.closed.store(true, Ordering::SeqCst);
        self.inner.stop.cancel();
        let pending = self
            .inner
            .pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(run) = pending {
            run.await;
        }
        let timers =
            std::mem::take(&mut *self.timers.lock().unwrap_or_else(PoisonError::into_inner));
        for timer in timers {
            // A timer task has nothing to report; a panic was already logged.
            timer.await.ok();
        }
    }
}
