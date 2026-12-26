//! What telemetry may know about the app.

use std::sync::Arc;

use fl_base::Error;
use fl_base::error::LimitKind;
use fl_base::paths::ProjectTrust;
use fl_config::HarnessConfig;
use fl_proto::access_mode::ActiveAccessMode;
use fl_proto::mcp::McpServerView;

/// Facts about the running app. Telemetry sends counts and states of them, never names or paths.
#[derive(Clone)]
pub struct TelemetryFacts {
    pub access_mode: ActiveAccessMode,
    pub trust: ProjectTrust,
    pub has_config_error: bool,
    /// Where keys are kept, such as `keyring`.
    pub secret_backend: String,
    pub sandbox_enabled: bool,
    /// Which confinement the system offers, `none` without one.
    pub sandbox_kind: String,
    pub sandbox_available: bool,
    pub sandbox_warning: bool,
    pub mcp_servers: Vec<McpServerView>,
    pub skill_count: usize,
    pub skill_errors: usize,
    pub skill_warnings: usize,
    pub memory_records: usize,
    /// State of shell checkpoints, such as `ready` or `off`.
    pub shell_checkpoints: String,
}

/// How a provider request failed, as far as telemetry classifies it. Status and retry are on the error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderFailure {
    /// The answer broke the rules of its protocol; `outcome` is the one of its receipt.
    Response { outcome: String },
    /// No connection, no answer in time, or a refusal. `reason` is `proxy`, `timeout`, `network` or `http`.
    Transport {
        reason: &'static str,
        provider_code: Option<String>,
        limit_kind: Option<LimitKind>,
    },
}

/// Reads the app for telemetry.
pub trait TelemetrySource: Send + Sync {
    fn config(&self) -> Arc<HarnessConfig>;

    /// `None` until the app is up.
    fn facts(&self) -> Option<TelemetryFacts>;

    /// `None` when no provider request made `error`.
    fn provider_failure(&self, error: &Error) -> Option<ProviderFailure>;
}
