use std::path::Path;

use fl_app_config::{os_sandbox_for, permission_rules, same_rule, sandbox_for};
use fl_events::approval::{PermissionAction, PermissionPolicy};
use serde_json::json;

use crate::support::config;

#[test]
fn defaults_come_first_and_only_whole_path_denials_reach_the_system_sandbox() {
    let settings = config(json!({
        "sandbox": { "enabled": true },
        "permissions": { "externalPath": "deny", "rules": [
            { "action": "write", "policy": "deny", "pathPrefix": "secret" },
            { "action": "write", "policy": "deny", "pathPrefix": "other", "tool": "bash" }
        ] }
    }));
    let rules = permission_rules(&settings);
    assert_eq!(rules.len(), 9);
    assert!(rules[..7].iter().all(|rule| rule.baseline));
    assert!(!same_rule(&rules[7], &rules[8]));
    let opens_folders = |settings: &_| {
        let rules = permission_rules(settings);
        rules.iter().any(|rule| {
            rule.action == PermissionAction::ExternalPath && rule.policy == PermissionPolicy::Allow
        })
    };
    assert!(!opens_folders(&settings), "not even the temporary ones");
    assert!(opens_folders(&config(json!({}))));
    let cwd = Path::new("/work");
    let os = os_sandbox_for(&settings, cwd).expect("enabled");
    assert_eq!(
        os.read_only_paths,
        [fl_ports::permission_path("secret", cwd)]
    );
    let off = config(json!({ "sandbox": { "enabled": false } }));
    assert!(sandbox_for(&off, cwd).is_none() && os_sandbox_for(&off, cwd).is_none());
}
