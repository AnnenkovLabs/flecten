//! The rules in force, and the mark that ends old approvals when they change.

use std::path::Path;

use fl_app_config::permission_rules;
use fl_base::hash::uuid;
use fl_base::paths::project_paths;
use fl_base::{Abort, Result, fs::write_atomic, json, task};
use fl_config::HarnessConfig;
use fl_policy::{RuleEngineOptions, permission_policy_key};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PolicyRevision {
    fingerprint: String,
    epoch: String,
}

/// The rules of the settings. Any change of them, also one that is later taken back, gives a new
/// epoch, so approvals that were kept on the disk do not come back to life.
pub(crate) async fn permission_authority(
    cwd: &Path,
    config: &HarnessConfig,
) -> Result<RuleEngineOptions> {
    let rules = permission_rules(config);
    let destructive = config.permissions.destructive;
    let fingerprint = permission_policy_key(&rules, destructive, None, None);
    let path = project_paths(cwd).flecten.join("permission-policy.json");
    let file = path.clone();
    let read = move || Ok(std::fs::read_to_string(file).ok());
    // A file nobody can read is as good as none: a new epoch is the safe answer.
    let stored = task::blocking("permission policy", Box::new(read))
        .await?
        .and_then(|text| json::parse_as::<PolicyRevision>(&text).ok())
        .filter(|stored| stored.fingerprint == fingerprint && is_uuid(&stored.epoch));
    let epoch = match stored {
        Some(stored) => stored.epoch,
        None => {
            let revision = PolicyRevision {
                fingerprint,
                epoch: uuid(),
            };
            let text = json::stringify(&serde_json::to_value(&revision)?);
            write_atomic(&path, text.into_bytes(), Some(0o600), &Abort::new()).await?;
            revision.epoch
        }
    };
    Ok(RuleEngineOptions {
        rules,
        destructive: Some(destructive),
        grant_epoch: Some(epoch),
        lines: None,
    })
}

fn is_uuid(text: &str) -> bool {
    text.len() == 36
        && text.bytes().enumerate().all(|(at, byte)| match at {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        })
}

#[cfg(test)]
mod tests {
    use fl_base::testing::temp_dir;
    use fl_config::parse_config;
    use serde_json::json;

    use super::*;

    async fn epoch(cwd: &Path, shell: &str) -> Option<String> {
        let config = parse_config(json!({ "permissions": { "shell": shell } })).unwrap();
        permission_authority(cwd, &config)
            .await
            .unwrap()
            .grant_epoch
    }

    #[tokio::test]
    async fn rules_that_changed_and_came_back_do_not_revive_old_approvals() {
        let cwd = temp_dir();
        let first = epoch(&cwd, "ask").await;
        assert!(first.is_some());
        assert_eq!(epoch(&cwd, "ask").await, first);
        assert_ne!(epoch(&cwd, "allow").await, first);
        assert_ne!(epoch(&cwd, "ask").await, first);
    }

    #[tokio::test]
    async fn a_broken_file_gives_a_new_epoch_instead_of_a_failed_start() {
        let cwd = temp_dir();
        let first = epoch(&cwd, "ask").await;
        let path = project_paths(&cwd).flecten.join("permission-policy.json");
        std::fs::write(&path, "{ \"epoch\":").unwrap();
        let second = epoch(&cwd, "ask").await;
        assert_ne!(second, first);
        assert_eq!(epoch(&cwd, "ask").await, second);
    }
}
