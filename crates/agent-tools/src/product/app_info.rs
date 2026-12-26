//! The part of `settings.get` and `status` that these tools read.

use fl_base::Result;
use fl_config::{HarnessConfig, ModelConfig};
use indexmap::IndexMap;
use serde::Deserialize;
use serde_json::Value;

use crate::host::AgentHost;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Provider {
    pub(super) id: String,
    #[serde(default)]
    pub(super) name: String,
    #[serde(default)]
    pub(super) active: bool,
    #[serde(default)]
    pub(super) api_key_set: bool,
    #[serde(default)]
    pub(super) auth_command_set: bool,
    pub(super) api_key_env: Option<String>,
    #[serde(default)]
    pub(super) key_source: String,
    #[serde(default)]
    pub(super) models: IndexMap<String, ModelConfig>,
}

impl Provider {
    /// It has what it takes to answer, as far as settings tell.
    pub(super) fn usable(&self) -> bool {
        self.active || self.has_key()
    }

    pub(super) fn has_key(&self) -> bool {
        self.api_key_set
            || self.auth_command_set
            || self.api_key_env.as_deref().is_none_or(str::is_empty)
    }
}

#[derive(Default, Deserialize)]
pub(super) struct Sandbox {
    #[serde(default)]
    pub(super) enabled: bool,
    #[serde(default)]
    pub(super) available: bool,
    #[serde(default)]
    pub(super) kind: String,
    pub(super) warning: Option<String>,
}

#[derive(Default, Deserialize)]
pub(super) struct Snapshots {
    #[serde(default)]
    pub(super) state: String,
    pub(super) reason: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Server {
    pub(super) id: String,
    pub(super) state: String,
    pub(super) error: Option<String>,
    pub(super) last_error: Option<String>,
    #[serde(default)]
    pub(super) tools: u64,
}

#[derive(Default, Deserialize)]
pub(super) struct Servers {
    #[serde(default)]
    pub(super) servers: Vec<Server>,
}

#[derive(Deserialize)]
pub(super) struct Diagnostic {
    pub(super) message: String,
}

#[derive(Default, Deserialize)]
pub(super) struct Skills {
    #[serde(default)]
    pub(super) diagnostics: Vec<Diagnostic>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct AppInfo {
    pub(super) project: String,
    pub(super) project_root: Option<String>,
    pub(super) branch: String,
    pub(super) provider: String,
    pub(super) model: String,
    pub(super) reasoning: Option<String>,
    pub(super) access_mode: String,
    pub(super) context_window: u64,
    pub(super) max_output_tokens: u64,
    pub(super) providers: Vec<Provider>,
    pub(super) config_error: Option<String>,
    pub(super) trust_required: bool,
    pub(super) trust_accepted: bool,
    pub(super) sandbox: Sandbox,
    pub(super) shell_checkpoints: Snapshots,
    pub(super) mcp: Servers,
    pub(super) skills: Skills,
    pub(super) onboarding_required: bool,
}

#[derive(Deserialize)]
pub(super) struct Settings {
    pub(super) config: HarnessConfig,
    pub(super) info: AppInfo,
}

pub(super) async fn settings(host: &AgentHost) -> Result<Settings> {
    host.read("settings.get", Value::Null, "settings").await
}
