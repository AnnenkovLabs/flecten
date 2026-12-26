//! Failures of the core itself, as telemetry reports them.

use std::time::Duration;

use fl_base::{BoxFuture, Error};
use serde_json::json;

use crate::classify::{classify_failure, safe_code_token};
use crate::error_info::describe_error;
use crate::posthog::FlushOptions;
use crate::telemetry::TelemetryRuntime;
use crate::value::{merge, whole_ms};

/// How the move of old data went.
pub struct MigrationResult<'a> {
    pub ok: bool,
    pub duration_ms: f64,
    pub error: Option<&'a Error>,
}

impl TelemetryRuntime {
    pub fn record_migration(&self, result: MigrationResult<'_>) {
        let event = if result.ok {
            "storage.migration.completed"
        } else {
            "storage.migration.failed"
        };
        let mut properties = json!({ "duration_ms": whole_ms(result.duration_ms) });
        if let Some(error) = result.error.filter(|_| !result.ok) {
            let provider = self.core.source.provider_failure(error);
            merge(&mut properties, json!(classify_failure(error, provider)));
        }
        self.capture(event, properties);
    }

    /// Reports a failure of the core and sends it before the process may end.
    pub fn record_crash<'a>(&'a self, error: &Error) -> BoxFuture<'a, ()> {
        let details = describe_error(error);
        let mut properties = json!({ "source": "sidecar", "error_name": "Error" });
        let name = safe_code_token(&details.name);
        if !name.is_empty() {
            properties["error_name"] = name.into();
        }
        merge(&mut properties, json!({ "error_code": details.code }));
        let provider = self.core.source.provider_failure(error);
        merge(&mut properties, json!(classify_failure(error, provider)));
        self.capture("app.crashed", properties);
        Box::pin(async move {
            let options = FlushOptions {
                timeout: Some(Duration::from_secs(2)),
                bypass_backoff: true,
                throw_on_error: false,
            };
            let _ = self.client.flush(options).await;
        })
    }
}
