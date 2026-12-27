use std::path::{Path, PathBuf};
use std::sync::Arc;

use fl_config::{HarnessConfig, denied_path_prefixes};
use fl_events::approval::{PermissionAction, PermissionPolicy, PermissionRule};
use fl_exec::{SandboxKind, detect_sandbox};
use fl_policy::{
    CriticalPathInput, Platform, WorkspacePolicy, WorkspacePolicyOptions, chat_closed_paths,
    default_temp_permission_rules,
};
use fl_ports::{OsSandbox, SandboxPolicy, permission_path};
use serde::Serialize;

/// The rules of the settings: a default per kind of action, the temporary folders, then the
/// person's own rules.
pub fn permission_rules(config: &HarnessConfig) -> Vec<PermissionRule> {
    use PermissionAction as Action;
    let permissions = &config.permissions;
    let defaults = [
        (Action::Read, permissions.read),
        (Action::Write, permissions.write),
        (Action::Shell, permissions.shell),
        (Action::Network, permissions.network),
        (Action::Mcp, permissions.mcp),
        (Action::Skill, permissions.skill),
        (Action::ExternalPath, permissions.external_path),
    ];
    let mut rules: Vec<PermissionRule> = defaults
        .into_iter()
        .map(|(action, policy)| PermissionRule::new(action, policy).into_baseline())
        .collect();
    if permissions.external_path != PermissionPolicy::Deny {
        rules.extend(default_temp_permission_rules());
    }
    rules.extend(permissions.rules.iter().cloned());
    rules
}

/// The paths and hosts a session in `cwd` may use; `None` when the sandbox is off.
pub fn sandbox_for(config: &HarnessConfig, cwd: &Path) -> Option<Arc<dyn SandboxPolicy>> {
    let sandbox = &config.sandbox;
    sandbox.enabled.then(|| {
        Arc::new(WorkspacePolicy::new(WorkspacePolicyOptions {
            workspace_root: cwd.to_owned(),
            external_paths: Vec::new(),
            allow_network: sandbox.allow_network,
            read_deny_prefixes: sandbox.read_deny_prefixes.clone(),
            write_deny_prefixes: sandbox.write_deny_prefixes.clone(),
            env_allowlist: sandbox.env_allowlist.clone(),
        })) as Arc<dyn SandboxPolicy>
    })
}

/// The places of this computer that commands see only once the person opened them.
fn closed_paths() -> Vec<PathBuf> {
    let home = fl_base::paths::home_dir();
    let profile = fl_base::env::product("PROFILE");
    let closed = chat_closed_paths(&CriticalPathInput {
        platform: Platform::current(),
        home: &home.to_string_lossy(),
        env: &|name| std::env::var(name).ok(),
        profile: profile.as_deref().map(str::trim),
    });
    closed.into_iter().map(PathBuf::from).collect()
}

/// How processes started in `cwd` are confined; `None` when the sandbox is off.
pub fn os_sandbox_for(config: &HarnessConfig, cwd: &Path) -> Option<OsSandbox> {
    let sandbox = &config.sandbox;
    let denied = |action| {
        let prefixes = denied_path_prefixes(config, action).into_iter();
        prefixes.map(|path| permission_path(&path, cwd)).collect()
    };
    sandbox.enabled.then(|| OsSandbox {
        enabled: true,
        allow_network: sandbox.allow_network,
        workspace_root: cwd.to_owned(),
        env_allowlist: sandbox.env_allowlist.clone(),
        read_only_paths: denied(PermissionAction::Write),
        read_denied_paths: denied(PermissionAction::Read),
        closed_paths: closed_paths(),
        ..OsSandbox::default()
    })
}

/// Whether the system can confine commands, for the status screen.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SandboxStatus {
    pub enabled: bool,
    pub kind: &'static str,
    pub available: bool,
    pub reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

/// What the settings ask for and what this system offers.
pub fn sandbox_status(config: &HarnessConfig) -> SandboxStatus {
    let enabled = config.sandbox.enabled;
    let detection = detect_sandbox();
    let available = !enabled || detection.kind != SandboxKind::None;
    let warning = (!available).then(|| {
        format!(
            "OS sandbox is enabled in settings, but unavailable: {}",
            detection.reason
        )
    });
    SandboxStatus {
        enabled,
        kind: detection.kind.as_str(),
        available,
        reason: detection.reason,
        warning,
    }
}

/// Whether two rules decide the same thing; notes do not count.
pub fn same_rule(left: &PermissionRule, right: &PermissionRule) -> bool {
    left.action == right.action
        && left.policy == right.policy
        && left.checkpoint == right.checkpoint
        && left.tool == right.tool
        && left.path_prefix == right.path_prefix
        && left.request_key == right.request_key
        && left.cwd == right.cwd
        && left.risk == right.risk
}

/// The checks a run of the user's chat does on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KineticRunFlags {
    pub preflight: bool,
    pub shadow_verify: bool,
    pub critic: bool,
    pub turn_meter: bool,
}

/// Which checks a run gets, from the environment and whether a project is open.
pub fn kinetic_run_flags(project_root: Option<&Path>) -> KineticRunFlags {
    let set = |name: &str| std::env::var(name).is_ok_and(|value| value == "1");
    let benchmark = set("FLECTEN_BENCHMARK");
    let project = project_root.is_some();
    KineticRunFlags {
        preflight: project,
        shadow_verify: project,
        critic: !set("FLECTEN_NO_CRITIC") && (benchmark || set("FLECTEN_CRITIC")),
        turn_meter: benchmark,
    }
}
