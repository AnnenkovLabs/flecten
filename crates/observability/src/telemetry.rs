//! Product telemetry of one core process.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use fl_base::hash::uuid;
use fl_base::time::now_iso;
use fl_base::{BoxFuture, Error, Result};
use fl_events::event::Event;
use fl_ports::TelemetrySource;
use fl_proto::telemetry::{TelemetryClientEvent, TelemetryStatus, telemetry_event_category};
use serde_json::{Value, json};

use crate::commands::{CommandOutcome, field, track_command_telemetry};
use crate::config::resolve_posthog_settings;
use crate::distinct_id::{load_or_create_distinct_id, rotate_distinct_id};
use crate::posthog::{
    FlushOptions, PostHogBatchItem, PostHogClient, PostHogOptions, PostHogTarget,
};
use crate::sanitize::sanitize_properties;
use crate::tracker::TelemetryTracker;
use crate::value::whole_ms;
use crate::{Env, process_env};

/// How the runtime is set up. `None` fields take the defaults of a real run.
pub struct TelemetryOptions {
    pub cwd: PathBuf,
    pub source: Arc<dyn TelemetrySource>,
    pub env: Option<Env>,
    /// Zero never sends on a timer.
    pub flush_interval: Option<Duration>,
}

/// How the app came up.
#[derive(Debug, Clone, Copy, Default)]
pub struct StartupMetrics {
    pub startup_ms: f64,
    pub electron_startup_ms: Option<f64>,
    pub migration_needed: bool,
    pub interrupted_runs_count: u64,
    pub resumed_runs_count: u64,
}

pub(crate) struct Identity {
    pub(crate) app_session_id: String,
    pub(crate) distinct_id: Option<String>,
    pub(crate) ui_locale: &'static str,
}

pub(crate) struct Core {
    pub(crate) cwd: PathBuf,
    pub(crate) source: Arc<dyn TelemetrySource>,
    pub(crate) env: Env,
    identity: Mutex<Identity>,
}

/// Collects what the app does into anonymous events and sends them.
pub struct TelemetryRuntime {
    pub(crate) core: Arc<Core>,
    pub(crate) client: PostHogClient,
    tracker: Mutex<TelemetryTracker>,
    started: Instant,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl TelemetryRuntime {
    /// The timer that sends batches needs a tokio runtime.
    pub fn new(options: TelemetryOptions) -> Self {
        let core = Arc::new(Core {
            cwd: options.cwd,
            source: options.source,
            env: options.env.unwrap_or_else(process_env),
            identity: Mutex::new(Identity {
                app_session_id: uuid(),
                distinct_id: None,
                ui_locale: "en",
            }),
        });
        let target = core.clone();
        let client = PostHogClient::new(PostHogOptions {
            target: Box::new(move || {
                let settings = resolve_posthog_settings(&target.source.config(), &target.env);
                let batch_url = settings.batch_url.filter(|_| settings.active)?;
                Some(PostHogTarget {
                    api_key: settings.api_key,
                    batch_url,
                })
            }),
            flush_interval: options.flush_interval,
            batch_size: None,
            max_queue_size: None,
            now_ms: None,
        });
        let started = Instant::now();
        let clock = Box::new(move || started.elapsed().as_secs_f64() * 1000.0);
        Self {
            core,
            client,
            tracker: Mutex::new(TelemetryTracker::new(clock)),
            started,
        }
    }

    /// Reads or creates the anonymous identifier.
    pub fn init(&self) {
        let id = load_or_create_distinct_id(&self.core.cwd, &self.core.env);
        lock(&self.core.identity).distinct_id.get_or_insert(id);
    }

    /// A new identifier, unlinked from the old one.
    pub fn rotate_id(&self) -> Result<TelemetryStatus> {
        rotate_distinct_id(&self.core.cwd, &self.core.env)?;
        Ok(self.status())
    }

    pub fn status(&self) -> TelemetryStatus {
        let mut identity = lock(&self.core.identity);
        self.core.sync_distinct_id(&mut identity);
        let settings = resolve_posthog_settings(&self.core.source.config(), &self.core.env);
        TelemetryStatus {
            enabled: settings.enabled,
            diagnostics: settings.diagnostics,
            usage: settings.usage,
            active: settings.active,
            disabled_by_env: settings.disabled_by_env,
            configured: settings.configured,
            host: settings.host,
            distinct_id: identity.distinct_id.clone(),
        }
    }

    /// Queues one event, if telemetry is on and its category is allowed.
    pub fn capture(&self, event: &str, properties: Value) {
        let config = self.core.source.config();
        let settings = resolve_posthog_settings(&config, &self.core.env);
        if !settings.active {
            return;
        }
        if event != "telemetry.ping" {
            let allowed = match telemetry_event_category(event).as_str() {
                "usage" => settings.usage,
                _ => settings.diagnostics,
            };
            if !allowed {
                return;
            }
        }
        let (distinct_id, mut all) = {
            let mut identity = lock(&self.core.identity);
            self.core.sync_distinct_id(&mut identity);
            let id = identity.distinct_id.clone();
            let id = id.unwrap_or_else(|| format!("anon_{}", identity.app_session_id));
            (id, self.core.super_properties(&config, &identity))
        };
        if let (Value::Object(all), Value::Object(properties)) = (&mut all, properties) {
            all.extend(properties);
            all.insert("$lib".to_owned(), "flecten".into());
            all.insert("$lib_version".to_owned(), crate::APP_VERSION.into());
            all.insert("$process_person_profile".to_owned(), false.into());
        }
        self.client.enqueue(PostHogBatchItem {
            event: event.to_owned(),
            distinct_id,
            timestamp: now_iso(),
            uuid: uuid(),
            properties: sanitize_properties(all),
        });
    }

    /// Follows a session event.
    pub fn record_event(&self, event: &Event) {
        let config = self.core.source.config();
        lock(&self.tracker).handle_event(
            event,
            &mut |name, properties| self.capture(name, properties),
            &config,
        );
    }

    /// Follows a finished command.
    pub fn record_command(
        &self,
        input: &Value,
        ok: bool,
        duration_ms: f64,
        reply: Option<&Value>,
        error: Option<&Error>,
    ) {
        let config = self.core.source.config();
        if field(input, "type") == Some("settings.save")
            && !resolve_posthog_settings(&config, &self.core.env).active
        {
            self.client.clear();
        }
        let outcome = CommandOutcome {
            ok,
            duration_ms,
            reply,
            error,
            provider_failure: error.and_then(|error| self.core.source.provider_failure(error)),
        };
        track_command_telemetry(
            &mut lock(&self.tracker),
            input,
            &outcome,
            &mut |name, properties| self.capture(name, properties),
            &config,
        );
    }

    /// An event the window or the shell reports with `telemetry.track`.
    pub fn track_client(&self, raw: &Value) -> Result<()> {
        let parsed = TelemetryClientEvent::parse(raw.clone())
            .map_err(|issue| Error::invalid(format!("{}: {}", issue.path, issue.message)))?;
        if let TelemetryClientEvent::UiLocale(seen) = &parsed {
            lock(&self.core.identity).ui_locale = seen.locale.as_str();
            return Ok(());
        }
        let mut value = serde_json::to_value(&parsed)?;
        let name = field(&value, "event").unwrap_or_default().to_owned();
        self.capture(&name, value["properties"].take());
        Ok(())
    }

    /// Sends a ping now and says why when it cannot.
    pub fn send_manual(&self) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            let settings = resolve_posthog_settings(&self.core.source.config(), &self.core.env);
            if !settings.enabled || (!settings.diagnostics && !settings.usage) {
                return Err(Error::invalid("Telemetry is disabled in settings"));
            }
            if settings.disabled_by_env {
                return Err(Error::invalid(
                    "Telemetry is disabled by environment variable",
                ));
            }
            if let Some(problem) = settings.url_error {
                return Err(Error::invalid(problem));
            }
            if settings.api_key.is_empty() {
                return Err(Error::invalid("PostHog API key is not configured"));
            }
            self.capture("telemetry.ping", json!({ "manual": true }));
            self.client
                .flush(FlushOptions {
                    timeout: Some(Duration::from_secs(5)),
                    throw_on_error: true,
                    bypass_backoff: true,
                })
                .await
        })
    }

    /// Reports the totals and sends what is left.
    pub fn shutdown(&self) -> BoxFuture<'_, ()> {
        let totals = lock(&self.tracker).totals();
        self.capture(
            "app.shutdown",
            json!({
                "uptime_ms": whole_ms(self.started.elapsed().as_secs_f64() * 1000.0),
                "runs_started": totals.runs_started,
                "runs_completed": totals.runs_completed,
                "tool_calls_total": totals.tool_calls,
                "errors_total": totals.errors,
            }),
        );
        self.client.shutdown()
    }
}
