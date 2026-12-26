use fl_proto::access_mode::{AccessMode, access_preset};
use serde::{Deserialize, Serialize};

pub use fl_events::approval::{PermissionAction, PermissionPolicy, PermissionRule};

/// Approval policy per kind of action.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PermissionsConfig {
    pub read: PermissionPolicy,
    pub write: PermissionPolicy,
    pub shell: PermissionPolicy,
    pub network: PermissionPolicy,
    pub mcp: PermissionPolicy,
    pub skill: PermissionPolicy,
    pub external_path: PermissionPolicy,
    /// Destructive shell operations that no checkpoint can undo.
    pub destructive: PermissionPolicy,
    /// How long a tool call waits for an answer before it is denied and the run goes on.
    pub approval_timeout_ms: u64,
    pub rules: Vec<PermissionRule>,
}

impl Default for PermissionsConfig {
    fn default() -> Self {
        let preset = access_preset(AccessMode::Agent, cfg!(windows)).permissions;
        PermissionsConfig {
            read: preset.read,
            write: preset.write,
            shell: preset.shell,
            network: preset.network,
            mcp: preset.mcp,
            skill: PermissionPolicy::Allow,
            external_path: preset.external_path,
            destructive: PermissionPolicy::Ask,
            approval_timeout_ms: 300_000,
            rules: Vec::new(),
        }
    }
}

/// Process sandbox settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SandboxConfig {
    pub enabled: bool,
    pub allow_network: bool,
    pub read_deny_prefixes: Vec<String>,
    pub write_deny_prefixes: Vec<String>,
    pub env_allowlist: Vec<String>,
}

impl Default for SandboxConfig {
    fn default() -> Self {
        let preset = access_preset(AccessMode::Agent, cfg!(windows)).sandbox;
        SandboxConfig {
            enabled: preset.enabled,
            allow_network: preset.allow_network,
            read_deny_prefixes: Vec::new(),
            write_deny_prefixes: Vec::new(),
            env_allowlist: crate::terminal_env::default_terminal_env_allowlist(cfg!(windows)),
        }
    }
}
