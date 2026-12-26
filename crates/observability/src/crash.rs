//! The report written when the core fails.

use fl_base::redact::redact;
use fl_base::time::{iso, now_ms};
use serde_json::{Value, json};

use crate::error_info::ErrorDetails;
use crate::redact::redact_deep;
use crate::value::merge;

const MAX_LOGS: usize = 50;

/// What goes into a crash report.
pub struct CrashReportInput<'a> {
    pub error: ErrorDetails,
    pub trace_id: &'a str,
    /// Epoch milliseconds; `None` is now.
    pub now_ms: Option<i64>,
    pub session_id: Option<&'a str>,
    pub version: Option<&'a str>,
    pub recent_logs: Vec<Value>,
}

/// The redacted report with the last 50 log records.
pub fn build_crash_report(input: CrashReportInput<'_>) -> Value {
    let skip = input.recent_logs.len().saturating_sub(MAX_LOGS);
    let mut report = json!({
        "ts": iso(input.now_ms.unwrap_or_else(now_ms)),
        "error": input.error,
        "traceId": redact(input.trace_id),
        "recentLogs": input.recent_logs.into_iter().skip(skip).collect::<Vec<_>>(),
    });
    merge(
        &mut report,
        json!({
            "sessionId": input.session_id.map(redact),
            "version": input.version.map(redact),
        }),
    );
    redact_deep(&report)
}
