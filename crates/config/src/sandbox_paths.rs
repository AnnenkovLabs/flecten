//! What the sandbox must hide or protect, as the settings spell it.

use crate::schema::{HarnessConfig, PermissionAction, PermissionPolicy};

/// The configured deny prefixes for reading or writing, followed by those of whole-action deny
/// rules. Not yet resolved against a project.
pub fn denied_path_prefixes(config: &HarnessConfig, action: PermissionAction) -> Vec<String> {
    let mut prefixes = match action {
        PermissionAction::Read => config.sandbox.read_deny_prefixes.clone(),
        PermissionAction::Write => config.sandbox.write_deny_prefixes.clone(),
        _ => return Vec::new(),
    };
    let rules = config.permissions.rules.iter().filter(|rule| {
        rule.action == action
            && rule.policy == PermissionPolicy::Deny
            && rule.tool.is_none()
            && rule.request_key.is_none()
            && rule.risk.is_none()
    });
    prefixes.extend(rules.filter_map(|rule| rule.path_prefix.clone()));
    prefixes
}
