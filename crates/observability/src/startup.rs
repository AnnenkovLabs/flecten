//! The event of an app that came up.

use fl_ports::TelemetryFacts;
use fl_proto::hooks::HookName;
use serde_json::json;

use crate::command_health::summarize_mcp_health;
use crate::sanitize::{normalize_model, normalize_provider};
use crate::telemetry::{StartupMetrics, TelemetryRuntime};
use crate::tracker::protocol_of;
use crate::value::{merge, whole_ms};

impl TelemetryRuntime {
    /// Reports that the app is up and sends it at once.
    pub fn record_startup(&self, metrics: StartupMetrics) {
        let config = self.core.source.config();
        let facts = self.core.source.facts();
        let facts = facts.as_ref();
        let count = |read: fn(&TelemetryFacts) -> usize| facts.map_or(0, read);
        let hooks: usize = HookName::ALL
            .iter()
            .map(|&name| config.hooks.get(name).len())
            .sum();
        let servers = facts
            .into_iter()
            .flat_map(|facts| &facts.mcp_servers)
            .map(|server| {
                let needs_sign_in = server
                    .problem
                    .as_ref()
                    .is_some_and(|problem| problem.kind.as_str() == "sign_in");
                (
                    server.state.as_str().to_owned(),
                    needs_sign_in,
                    server.tools.len() as u64,
                )
            });
        let trust = facts.map_or(json!("unknown"), |facts| json!(facts.trust));
        let translates = config.translation.as_ref().is_some_and(|t| t.enabled);
        let engine = config.voice.as_ref().and_then(|voice| voice.engine);
        let mut properties = json!({
            "startup_ms": whole_ms(metrics.startup_ms),
            "migration_needed": metrics.migration_needed,
            "trust_state": trust,
            "has_config_error": facts.is_some_and(|facts| facts.has_config_error),
            "secret_backend": facts.map_or("unknown", |facts| facts.secret_backend.as_str()),
            "sandbox_available": facts.is_some_and(|facts| facts.sandbox_available),
            "sandbox_has_warning": facts.is_some_and(|facts| facts.sandbox_warning),
            "provider_count": config.providers.len(),
            "active_provider": normalize_provider(&config.provider),
            "active_protocol": protocol_of(&config, &config.provider),
            "active_model": normalize_model(&config.provider, &config.model),
            "mcp_server_count": config.mcp.servers.len(),
            "skill_count": count(|facts| facts.skill_count),
            "skill_errors_count": count(|facts| facts.skill_errors),
            "skill_warnings_count": count(|facts| facts.skill_warnings),
            "hook_count": hooks,
            "memory_records": count(|facts| facts.memory_records),
            "translation_enabled": translates,
            "voice_engine": engine.map_or(json!("api"), |engine| json!(engine)),
            "shell_checkpoints_state":
                facts.map_or("off", |facts| facts.shell_checkpoints.as_str()),
            "interrupted_runs_count": metrics.interrupted_runs_count,
            "resumed_runs_count": metrics.resumed_runs_count,
        });
        merge(&mut properties, summarize_mcp_health(servers));
        merge(
            &mut properties,
            json!({ "electron_startup_ms": metrics.electron_startup_ms.map(whole_ms) }),
        );
        self.capture("app.started", properties);
        self.client.flush_in_background();
    }
}
