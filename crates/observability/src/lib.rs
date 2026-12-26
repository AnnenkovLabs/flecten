//! Local diagnostics and anonymous product telemetry. Prompts, outputs, paths and credentials never
//! leave through either.

#![recursion_limit = "256"]

mod bundle;
mod classify;
mod command_health;
mod command_surfaces;
mod commands;
mod config;
mod context_events;
mod crash;
mod distinct_id;
mod error_info;
mod event_data;
mod failures;
mod http;
mod journal;
mod payloads;
mod posthog;
mod recorder;
mod redact;
mod runtime;
mod sanitize;
mod startup;
mod super_properties;
mod telemetry;
mod tracker;
mod tracker_events;
mod value;

pub use bundle::{DiagnosticsInput, build_diagnostics_bundle, describe_config_shape};
pub use classify::{
    FailureClassification, ToolFailureDetail, classify_failure, classify_tool_failure_detail,
};
pub use commands::{CommandOutcome, track_command_telemetry};
pub use config::{
    ResolvedPostHogSettings, is_telemetry_disabled_by_env, resolve_posthog_batch_url,
    resolve_posthog_settings,
};
pub use crash::{CrashReportInput, build_crash_report};
pub use distinct_id::{
    distinct_id_path, load_or_create_distinct_id, read_distinct_id, rotate_distinct_id,
};
pub use error_info::{ErrorDetails, describe_error, describe_error_value};
pub use event_data::{operational_data, transient_diagnostic};
pub use failures::MigrationResult;
pub use posthog::{FlushOptions, PostHogBatchItem, PostHogClient, PostHogOptions, PostHogTarget};
pub use redact::redact_deep;
pub use runtime::{DiagnosticsBundleFile, DiagnosticsRuntime};
pub use sanitize::{normalize_model, normalize_provider, normalize_tool_name, sanitize_properties};
pub use super_properties::configured_access_mode;
pub use telemetry::{StartupMetrics, TelemetryOptions, TelemetryRuntime};
pub use tracker::{TelemetryTracker, TrackerTotals};

/// Where an event of the product goes: its name and properties.
pub type TelemetryEmit<'a> = dyn FnMut(&str, serde_json::Value) + 'a;

/// Reads one environment variable.
pub type Env = std::sync::Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// The environment of this process.
pub fn process_env() -> Env {
    std::sync::Arc::new(|name| std::env::var(name).ok())
}

const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// The system and processor names that the dashboards already group by.
fn platform_name() -> &'static str {
    match std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        other => other,
    }
}

fn arch_name() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => other,
    }
}
