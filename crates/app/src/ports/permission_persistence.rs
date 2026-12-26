//! "Always allow" as rules in the settings of the project.

use std::path::Path;

use fl_app_config::{config_secrets, same_rule};
use fl_base::redact::Redactor;
use fl_base::{Abort, Result};
use fl_config::{HarnessConfig, SaveOptions, save_config};
use fl_events::approval::PermissionRule;

/// The settings with the rules added, or nothing when they are all there.
fn with_remembered_rules(
    config: &HarnessConfig,
    rules: Vec<PermissionRule>,
) -> Result<Option<HarnessConfig>> {
    let mut rules = serde_json::to_value(rules)?;
    Redactor::new(&config_secrets(config)).value(&mut rules);
    let rules: Vec<PermissionRule> = fl_base::json::from_value(rules)?;
    let saved = &config.permissions.rules;
    let additions: Vec<PermissionRule> = rules
        .into_iter()
        .filter(|rule| !saved.iter().any(|known| same_rule(known, rule)))
        .collect();
    if additions.is_empty() {
        return Ok(None);
    }
    let mut next = config.clone();
    next.permissions.rules.extend(additions);
    Ok(Some(next))
}

/// Saves the rules and gives the settings with them; the settings stay as they are when nothing
/// is new or the write fails.
pub(crate) async fn remember_rules(
    cwd: &Path,
    config: &HarnessConfig,
    rules: Vec<PermissionRule>,
    signal: Abort,
) -> Result<Option<HarnessConfig>> {
    signal.check()?;
    let Some(next) = with_remembered_rules(config, rules)? else {
        return Ok(None);
    };
    let options = SaveOptions {
        abort: signal,
        ..SaveOptions::default()
    };
    save_config(cwd, &next, options).await?;
    Ok(Some(next))
}

#[cfg(test)]
mod tests {
    use fl_base::testing::temp_dir;
    use fl_config::parse_config;
    use fl_events::approval::{PermissionAction, PermissionPolicy};
    use serde_json::json;

    use super::*;

    fn rule(target: &str) -> PermissionRule {
        PermissionRule {
            target: Some(target.to_owned()),
            ..PermissionRule::new(PermissionAction::Shell, PermissionPolicy::Allow)
        }
    }

    #[test]
    fn a_rule_is_added_once_and_without_keys() {
        let config = parse_config(json!({ "providers": { "a": {
            "name": "A", "protocol": "openai-chat", "baseUrl": "http://a.test/v1",
            "apiKey": "very-secret-key", "models": {}
        } } }))
        .unwrap();
        let rules = vec![rule("curl very-secret-key"), rule("ls")];
        let next = with_remembered_rules(&config, rules)
            .unwrap()
            .expect("new rules");
        let added = &next.permissions.rules[config.permissions.rules.len()..];
        assert_eq!(added.len(), 2);
        assert!(
            !added[0]
                .target
                .as_deref()
                .unwrap()
                .contains("very-secret-key")
        );
        assert!(
            with_remembered_rules(&next, vec![rule("ls")])
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn a_cancelled_approval_saves_nothing() {
        let cwd = temp_dir();
        let config = parse_config(json!({})).unwrap();
        let signal = Abort::new();
        signal.cancel();
        assert!(
            remember_rules(&cwd, &config, vec![rule("ls")], signal)
                .await
                .is_err()
        );
        assert_eq!(std::fs::read_dir(&*cwd).unwrap().count(), 0);
    }
}
