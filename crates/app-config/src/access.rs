use fl_base::{Error, Result};
use fl_config::HarnessConfig;
use fl_events::approval::PermissionPolicy;
use fl_proto::access_mode::{AccessMode, Policy, access_preset};

fn policy(policy: Policy) -> PermissionPolicy {
    match policy {
        Policy::Deny => PermissionPolicy::Deny,
        Policy::Auto => PermissionPolicy::Auto,
        Policy::Ask => PermissionPolicy::Ask,
        Policy::Allow => PermissionPolicy::Allow,
    }
}

/// A copy of the settings in the named access mode; everything else stays.
pub fn config_with_access_mode(config: &HarnessConfig, mode: &str) -> Result<HarnessConfig> {
    let mode = AccessMode::ALL
        .iter()
        .find(|known| known.as_str() == mode)
        .copied()
        .ok_or_else(|| Error::invalid(format!("unknown access mode: {mode}")))?;
    let preset = access_preset(mode, cfg!(windows));
    let mut next = config.clone();
    let permissions = &mut next.permissions;
    permissions.read = policy(preset.permissions.read);
    permissions.write = policy(preset.permissions.write);
    permissions.shell = policy(preset.permissions.shell);
    permissions.network = policy(preset.permissions.network);
    permissions.mcp = policy(preset.permissions.mcp);
    permissions.skill = policy(preset.permissions.skill);
    permissions.external_path = policy(preset.permissions.external_path);
    permissions.destructive = policy(preset.permissions.destructive);
    next.sandbox.enabled = preset.sandbox.enabled;
    next.sandbox.allow_network = preset.sandbox.allow_network;
    Ok(next)
}
