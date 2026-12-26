//! The one access choice that sets both the approval policy and the execution boundary.

use serde::{Deserialize, Serialize};

use crate::{Issue, str_enum};

str_enum!(AccessMode { Agent = "agent", Confirm = "confirm", Full = "full" });
str_enum!(ActiveAccessMode { Agent = "agent", Confirm = "confirm", Full = "full", Custom = "custom" });
str_enum!(Policy { Deny = "deny", Auto = "auto", Ask = "ask", Allow = "allow" });

/// Approval policy per kind of action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionFields {
    pub read: Policy,
    pub write: Policy,
    pub shell: Policy,
    pub network: Policy,
    pub mcp: Policy,
    pub skill: Policy,
    pub external_path: Policy,
    pub destructive: Policy,
}

/// Process sandbox switches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SandboxChoice {
    pub enabled: bool,
    pub allow_network: bool,
}

/// What one access mode sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccessPreset {
    pub permissions: PermissionFields,
    pub sandbox: SandboxChoice,
}

/// OS process sandboxing is off by default on Windows.
pub fn default_sandbox_enabled(windows: bool) -> bool {
    !windows
}

/// The settings of a mode; pass `cfg!(windows)` for this machine.
pub fn access_preset(mode: AccessMode, windows: bool) -> AccessPreset {
    use Policy::{Allow, Ask};
    let (change, outside) = match mode {
        AccessMode::Agent => (Allow, Ask),
        AccessMode::Confirm => (Ask, Ask),
        AccessMode::Full => (Allow, Allow),
    };
    AccessPreset {
        permissions: PermissionFields {
            read: Allow,
            write: change,
            shell: change,
            network: Allow,
            mcp: change,
            skill: Allow,
            external_path: outside,
            destructive: outside,
        },
        sandbox: SandboxChoice {
            enabled: mode != AccessMode::Full && default_sandbox_enabled(windows),
            allow_network: true,
        },
    }
}

/// The mode that matches the settings exactly, else `Custom`.
pub fn active_access_mode(
    permissions: Option<&PermissionFields>,
    sandbox: Option<&SandboxChoice>,
    windows: bool,
) -> ActiveAccessMode {
    for &mode in AccessMode::ALL {
        let preset = access_preset(mode, windows);
        if permissions == Some(&preset.permissions) && sandbox == Some(&preset.sandbox) {
            return match mode {
                AccessMode::Agent => ActiveAccessMode::Agent,
                AccessMode::Confirm => ActiveAccessMode::Confirm,
                AccessMode::Full => ActiveAccessMode::Full,
            };
        }
    }
    ActiveAccessMode::Custom
}

/// Sets the mode and keeps everything else the settings hold.
pub fn apply_access_mode(
    permissions: Option<&mut PermissionFields>,
    sandbox: Option<&mut SandboxChoice>,
    mode: AccessMode,
    windows: bool,
) -> Result<(), Issue> {
    let (Some(permissions), Some(sandbox)) = (permissions, sandbox) else {
        return Err(Issue::at(
            "",
            "",
            "Access settings must be loaded before choosing a mode",
        ));
    };
    let preset = access_preset(mode, windows);
    *permissions = preset.permissions;
    *sandbox = preset.sandbox;
    Ok(())
}
