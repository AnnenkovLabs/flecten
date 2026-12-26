//! What telemetry may know of the app. It is read again with every status, not with every event.

use std::sync::Arc;

use fl_app_config::ShellSnapshotStatus;
use fl_base::{Error, Result};
use fl_config::HarnessConfig;
use fl_events::mcp_status::McpServerStatus;
use fl_ports::{ProviderFailure, TelemetryFacts, TelemetrySource};
use fl_proto::mcp::{McpAccess, McpKind, McpServerView, McpToolView};
use fl_provider_wire::{Origin, ProviderError};
use fl_skills::DiagnosticLevel;

use crate::live::Live;
use crate::service::{AppInfo, AppService};

pub(super) struct Facts {
    config: Live<Arc<HarnessConfig>>,
    facts: Live<TelemetryFacts>,
}

/// A server without its names and texts: telemetry counts servers and tools.
fn nameless(server: McpServerStatus) -> McpServerView {
    let tool = McpToolView {
        id: String::new(),
        name: String::new(),
        title: String::new(),
        description: String::new(),
        read_only: None,
        destructive: None,
        icon: None,
        app: None,
        app_only: None,
        free: None,
        access: McpAccess::Default,
    };
    McpServerView {
        id: String::new(),
        name: String::new(),
        icon: None,
        website: None,
        description: None,
        kind: McpKind::Local,
        target: String::new(),
        enabled: true,
        module: None,
        state: server.state,
        problem: server.problem,
        signed_in: None,
        read_only: None,
        protocol: None,
        tools: vec![tool; usize::try_from(server.tools).unwrap_or_default()],
    }
}

fn facts(info: &AppInfo) -> TelemetryFacts {
    let count = |level| {
        let diagnostics = info.skills.diagnostics.iter();
        diagnostics.filter(|item| item.level == level).count()
    };
    TelemetryFacts {
        access_mode: info.access_mode,
        trust: info.trust_state,
        has_config_error: info.config_error.is_some(),
        secret_backend: info.secret_backend.to_owned(),
        sandbox_enabled: info.sandbox.enabled,
        sandbox_kind: info.sandbox.kind.to_owned(),
        sandbox_available: info.sandbox.available,
        sandbox_warning: info.sandbox.warning.is_some(),
        mcp_servers: info.mcp.servers.iter().cloned().map(nameless).collect(),
        skill_count: info.skills.count,
        skill_errors: count(DiagnosticLevel::Error),
        skill_warnings: count(DiagnosticLevel::Warning),
        memory_records: info.memory.records,
        shell_checkpoints: match info.shell_checkpoints.state {
            ShellSnapshotStatus::Ready => "ready",
            ShellSnapshotStatus::Indexing => "indexing",
            ShellSnapshotStatus::Off => "off",
            ShellSnapshotStatus::Unavailable => "unavailable",
        }
        .to_owned(),
    }
}

impl Facts {
    pub fn read(app: &AppService) -> Result<Arc<Self>> {
        Ok(Arc::new(Self {
            config: Live::new(app.config()),
            facts: Live::new(facts(&app.info(None)?)),
        }))
    }

    /// Reads the app again and gives what the window shows of it.
    pub fn refresh(&self, app: &AppService) -> Result<AppInfo> {
        let info = app.info(None)?;
        self.config.set(app.config());
        self.facts.set(facts(&info));
        Ok(info)
    }
}

impl TelemetrySource for Facts {
    fn config(&self) -> Arc<HarnessConfig> {
        self.config.get()
    }

    fn facts(&self) -> Option<TelemetryFacts> {
        Some(self.facts.get())
    }

    fn provider_failure(&self, error: &Error) -> Option<ProviderFailure> {
        let failure = ProviderError::of(error)?;
        match failure.origin {
            Origin::Response(_) => failure.response.as_ref().map(|response| {
                let outcome = response.outcome.clone();
                ProviderFailure::Response { outcome }
            }),
            Origin::Transport(reason) => Some(ProviderFailure::Transport {
                reason: reason.as_str(),
                provider_code: failure.provider_code.clone(),
                limit_kind: failure.limit_kind,
            }),
            _ => None,
        }
    }
}
