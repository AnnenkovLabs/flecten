//! What every event says about the app.

use fl_base::env::{os_release, product_from};
use fl_base::hash::uuid;
use fl_config::HarnessConfig;
use fl_proto::access_mode::{
    ActiveAccessMode, PermissionFields, SandboxChoice, active_access_mode,
};
use serde_json::{Value, json};

use crate::config::build_commit;
use crate::distinct_id::read_distinct_id;
use crate::telemetry::{Core, Identity};

/// The access mode the settings amount to.
pub fn configured_access_mode(config: &HarnessConfig) -> ActiveAccessMode {
    let p = &config.permissions;
    let permissions = PermissionFields {
        read: p.read,
        write: p.write,
        shell: p.shell,
        network: p.network,
        mcp: p.mcp,
        skill: p.skill,
        external_path: p.external_path,
        destructive: p.destructive,
    };
    let sandbox = SandboxChoice {
        enabled: config.sandbox.enabled,
        allow_network: config.sandbox.allow_network,
    };
    active_access_mode(Some(&permissions), Some(&sandbox), cfg!(windows))
}

impl Core {
    /// Each open workspace runs its own process, so a rotation made in another one arrives by file.
    pub(crate) fn sync_distinct_id(&self, identity: &mut Identity) {
        let Some(stored) = read_distinct_id(&self.cwd, &self.env) else {
            return;
        };
        if identity.distinct_id.as_deref() == Some(&stored) {
            return;
        }
        // A session ID kept across the change would link the old identifier to the new one.
        if identity.distinct_id.is_some() {
            identity.app_session_id = uuid();
        }
        identity.distinct_id = Some(stored);
    }

    pub(crate) fn super_properties(&self, config: &HarnessConfig, identity: &Identity) -> Value {
        let read = |name: &str| (self.env)(name);
        let facts = self.source.facts();
        let facts = facts.as_ref();
        let is_set = |name: &str| product_from(name, &read).as_deref() == Some("1");
        let commit = Some(build_commit().to_owned())
            .filter(|commit| !commit.is_empty())
            .or_else(|| product_from("COMMIT", &read).filter(|commit| !commit.is_empty()));
        json!({
            "app_version": crate::APP_VERSION,
            "app_commit": commit.as_deref().unwrap_or("unknown"),
            "os": crate::platform_name(),
            "os_release": os_release(),
            "arch": crate::arch_name(),
            "bun_version": "unknown",
            "is_packaged": is_set("PACKAGED"),
            "projectless": is_set("PROJECTLESS"),
            "ui_locale": identity.ui_locale,
            "access_mode": facts.map_or_else(
                || json!(configured_access_mode(config)),
                |facts| json!(facts.access_mode),
            ),
            "sandbox_enabled": facts.map_or(config.sandbox.enabled, |facts| facts.sandbox_enabled),
            "sandbox_kind": facts.map_or("none", |facts| facts.sandbox_kind.as_str()),
            "conversation_mode": if config.conversation.enabled { "talker_worker" } else { "single" },
            "update_channel": config.update.channel,
            "app_session_id": identity.app_session_id,
        })
    }
}
