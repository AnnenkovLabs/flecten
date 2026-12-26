//! Local, bounded operational evidence. Prompts, outputs and credentials never enter it.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::time::Duration;

use fl_base::fs::{AppendFile, write_atomic_sync};
use fl_base::hash::uuid;
use fl_base::json::{stringify, stringify_pretty};
use fl_base::paths::project_paths;
use fl_base::time::now_iso;
use fl_base::{BoxFuture, Error, Result};
use fl_config::HarnessConfig;
use fl_events::event::{Event, EventKind};
use serde_json::{Map, Value, json};

use crate::bundle::{DiagnosticsInput, build_diagnostics_bundle};
use crate::crash::{CrashReportInput, build_crash_report};
use crate::error_info::{ErrorDetails, describe_error};
use crate::event_data::{operational_data, transient_diagnostic};
use crate::journal::Writer;
use crate::redact::redact_deep;
use crate::value::merge;

const MAX_LOG_BYTES: u64 = 2 * 1024 * 1024;
const MAX_RECENT: usize = 50;
const MAX_ERRORS: usize = 20;
const PRIVATE: Option<u32> = Some(0o600);

#[derive(Default)]
struct Seen {
    recent: VecDeque<Value>,
    errors: VecDeque<Value>,
    counts: Map<String, Value>,
}

/// An exported bundle: its file and its content.
#[derive(Debug, Clone)]
pub struct DiagnosticsBundleFile {
    pub path: PathBuf,
    pub report: Value,
}

/// Records events, crash reports and bundles under `<state>/diagnostics`.
pub struct DiagnosticsRuntime {
    cwd: PathBuf,
    directory: PathBuf,
    trace: String,
    seen: Mutex<Seen>,
    writer: Writer,
}

fn lock(seen: &Mutex<Seen>) -> MutexGuard<'_, Seen> {
    seen.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn append_record(directory: &Path, line: &str) -> Result<()> {
    let path = directory.join("events.jsonl");
    if std::fs::metadata(&path).is_ok_and(|entry| entry.len() >= MAX_LOG_BYTES) {
        let previous = directory.join("events.jsonl.previous");
        fl_base::fs::rename_with_retry(&path, &previous)?;
    }
    let mut file = AppendFile::open(&path, PRIVATE)?;
    file.end_line()?;
    file.append(format!("{line}\n").as_bytes(), false)
}

impl DiagnosticsRuntime {
    /// Diagnostics of the project in `cwd`.
    pub fn new(cwd: &Path) -> Self {
        Self {
            cwd: cwd.to_owned(),
            directory: project_paths(cwd).flecten.join("diagnostics"),
            trace: uuid(),
            seen: Mutex::new(Seen::default()),
            writer: Writer::new(),
        }
    }

    /// Counts the event and keeps its operational fields.
    pub fn record(&self, event: &Event) {
        if transient_diagnostic(event) {
            return;
        }
        let name = event.name();
        let error = match &event.kind {
            EventKind::Error(error) => Some(error),
            _ => None,
        };
        let session = event.session();
        let mut record = json!({
            "ts": now_iso(),
            "level": if error.is_some() { "error" } else { "info" },
            "event": name,
            "traceId": session.unwrap_or(&self.trace),
        });
        merge(
            &mut record,
            json!({ "sessionId": session, "errorCode": error.map(|error| &error.code) }),
        );
        record["data"] = operational_data(event);

        let mut seen = lock(&self.seen);
        let count = seen.counts.get(name).and_then(Value::as_u64).unwrap_or(0);
        seen.counts.insert(name.to_owned(), (count + 1).into());
        seen.recent.push_back(record.clone());
        if seen.recent.len() > MAX_RECENT {
            seen.recent.pop_front();
        }
        let errors = error.map(|error| {
            seen.errors.push_back(
                json!({ "name": "RunError", "message": error.message, "code": error.code }),
            );
            if seen.errors.len() > MAX_ERRORS {
                seen.errors.pop_front();
            }
            seen.errors
                .iter()
                .map(|e| stringify(&redact_deep(e)))
                .collect::<Vec<_>>()
        });
        // Queued under the lock, so files get records in the order of the counters.
        let directory = self.directory.clone();
        self.writer.enqueue(Box::new(move || {
            append_record(&directory, &stringify(&redact_deep(&record)))?;
            if let Some(errors) = errors {
                let text = format!("{}\n", errors.join("\n"));
                let path = directory.join("recent-errors.jsonl");
                write_atomic_sync(&path, text.as_bytes(), PRIVATE)?;
            }
            Ok(())
        }));
    }

    fn crash_report(&self, error: ErrorDetails, recent: Vec<Value>) -> (PathBuf, String) {
        let report = build_crash_report(CrashReportInput {
            error,
            trace_id: &self.trace,
            now_ms: None,
            session_id: None,
            version: Some(crate::APP_VERSION),
            recent_logs: recent,
        });
        (self.directory.join("crash.json"), stringify_pretty(&report))
    }

    /// Writes `crash.json` and waits until it is on disk.
    pub fn crash<'a>(&'a self, error: &Error) -> BoxFuture<'a, ()> {
        let recent = lock(&self.seen).recent.iter().cloned().collect();
        let (path, text) = self.crash_report(describe_error(error), recent);
        self.writer.enqueue(Box::new(move || {
            write_atomic_sync(&path, text.as_bytes(), PRIVATE)
        }));
        Box::pin(self.writer.flush())
    }

    /// Writes `crash.json` for every panic of the process, then lets the earlier hook run.
    pub fn monitor_panics(self: &Arc<Self>) {
        let runtime = Arc::downgrade(self);
        let earlier = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if let Some(runtime) = runtime.upgrade() {
                runtime.record_panic(&info.to_string());
            }
            earlier(info);
        }));
    }

    fn record_panic(&self, message: &str) {
        // The panic may come from code that holds the lock, so it is never waited for.
        let recent = match self.seen.try_lock() {
            Ok(seen) => seen.recent.iter().cloned().collect(),
            Err(TryLockError::Poisoned(seen)) => seen.into_inner().recent.iter().cloned().collect(),
            Err(TryLockError::WouldBlock) => Vec::new(),
        };
        let details = ErrorDetails {
            name: "Error".to_owned(),
            message: fl_base::redact::redact(message).into_owned(),
            code: None,
            stack: Some(std::backtrace::Backtrace::force_capture().to_string()),
        };
        let (path, text) = self.crash_report(details, recent);
        let _ = write_atomic_sync(&path, text.as_bytes(), PRIVATE);
    }

    /// Writes a bundle with the shape of the settings and the counters.
    pub fn bundle<'a>(
        &'a self,
        config: &'a HarnessConfig,
        config_path: &'a Path,
    ) -> BoxFuture<'a, Result<DiagnosticsBundleFile>> {
        Box::pin(async move {
            self.flush().await;
            let config = serde_json::to_value(config)?;
            let providers = config
                .get("providers")
                .and_then(Value::as_object)
                .map(|providers| {
                    providers
                        .iter()
                        .map(|(name, provider)| {
                            let mut entry = json!({ "name": name });
                            merge(&mut entry, provider.clone());
                            entry
                        })
                        .collect()
                })
                .unwrap_or_default();
            let (errors, metrics) = {
                let seen = lock(&self.seen);
                (
                    seen.errors.iter().cloned().collect::<Vec<_>>(),
                    seen.counts.clone(),
                )
            };
            let commit = fl_base::env::product("COMMIT");
            let text = |path: &Path| path.to_string_lossy().into_owned();
            let mut report = build_diagnostics_bundle(DiagnosticsInput {
                version: crate::APP_VERSION,
                commit: commit.as_deref().unwrap_or("unknown"),
                paths: vec![
                    ("workingDirectory".to_owned(), text(&self.cwd)),
                    ("config".to_owned(), text(config_path)),
                    ("diagnostics".to_owned(), text(&self.directory)),
                ],
                providers,
                recent_errors: &errors,
                config: &config,
                now_ms: None,
                platform: None,
            });
            report["metrics"] = Value::Object(metrics);
            merge(
                &mut report,
                json!({ "loggingError": self.writer.failure() }),
            );
            let path = self.directory.join(format!("bundle-{}.json", uuid()));
            let data = format!("{}\n", stringify_pretty(&report)).into_bytes();
            fl_base::fs::write_atomic(&path, data, PRIVATE, &fl_base::Abort::new()).await?;
            Ok(DiagnosticsBundleFile { path, report })
        })
    }

    /// Posts only the counters, and only when the settings name an endpoint and allow it.
    pub fn telemetry<'a>(&'a self, config: &'a HarnessConfig) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let settings = &config.telemetry;
            let Some(endpoint) = settings.endpoint.as_deref().filter(|e| !e.is_empty()) else {
                return Ok(());
            };
            if !settings.enabled {
                return Ok(());
            }
            let endpoint = url::Url::parse(endpoint)
                .map_err(|error| Error::invalid(format!("Invalid URL: {error}")))?;
            if !crate::config::is_allowed_endpoint(&endpoint) {
                return Err(Error::invalid(
                    "Telemetry requires HTTPS or a local endpoint",
                ));
            }
            let body = json!({
                "schemaVersion": 1,
                "version": crate::APP_VERSION,
                "platform": crate::platform_name(),
                "metrics": lock(&self.seen).counts,
            });
            let status = crate::http::post(
                &crate::http::http_client()?,
                endpoint.as_str(),
                &body,
                Duration::from_secs(3),
            )
            .await?;
            if !status.is_success() {
                return Err(Error::internal(format!(
                    "Telemetry HTTP {}",
                    status.as_u16()
                )));
            }
            Ok(())
        })
    }

    /// Waits until everything recorded so far is written.
    pub fn flush(&self) -> BoxFuture<'_, ()> {
        Box::pin(self.writer.flush())
    }
}
