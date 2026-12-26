//! What the App may do, and what to say when it may not.

use fl_base::Error;
use fl_proto_services::lines::{
    LinesGitHubNeed, LinesNeedStep, LinesPermission, LinesPermissionLevel,
};
use indexmap::IndexMap;

use crate::http::Accepted;
use crate::hub::Hub;
use crate::store::Data;

/// What the App asks for. Each one is used by an operation of the `github` tool or by the poller.
const PERMISSIONS: [(&str, &str); 10] = [
    ("metadata", "read"),
    ("contents", "write"),
    ("pull_requests", "write"),
    ("issues", "write"),
    ("checks", "write"),
    ("actions", "write"),
    ("workflows", "write"),
    ("vulnerability_alerts", "write"),
    ("security_events", "write"),
    ("secret_scanning_alerts", "write"),
];
type Granted = IndexMap<String, String>;

pub(crate) fn manifest_permissions() -> IndexMap<&'static str, &'static str> {
    PERMISSIONS.into_iter().collect()
}

fn has(granted: &Granted, name: &str, level: &str) -> bool {
    granted
        .get(name)
        .is_some_and(|own| own == level || own == "write" || own == "admin")
}

fn lacking(granted: &Granted) -> Vec<(&'static str, &'static str)> {
    PERMISSIONS
        .into_iter()
        .filter(|(name, level)| !has(granted, name, level))
        .collect()
}

fn listed(permissions: Vec<(&str, &str)>) -> Vec<LinesPermission> {
    permissions
        .into_iter()
        .map(|(name, level)| LinesPermission {
            name: name.to_owned(),
            level: match level {
                "read" => LinesPermissionLevel::Read,
                _ => LinesPermissionLevel::Write,
            },
        })
        .collect()
}

/// Where the person has to click so that the App gets what it lacks. An App that exists already is
/// first edited by its owner; then each installation accepts the change.
pub(crate) fn needs(data: &Data) -> Vec<LinesGitHubNeed> {
    let Some(app) = &data.app else {
        return Vec::new();
    };
    let Some(own) = &app.permissions else {
        return Vec::new();
    };
    let mut needs = Vec::new();
    let mine = lacking(own);
    if !mine.is_empty() {
        needs.push(LinesGitHubNeed {
            step: LinesNeedStep::App,
            url: format!("https://github.com/settings/apps/{}/permissions", app.slug),
            account: None,
            permissions: listed(mine),
        });
    }
    for item in &data.installations {
        let (Some(granted), Some(url)) = (&item.permissions, &item.url) else {
            continue;
        };
        // Only what the App already asks for can be accepted on the installation's page.
        let waiting: Vec<_> = lacking(granted)
            .into_iter()
            .filter(|(name, level)| has(own, name, level))
            .collect();
        if !waiting.is_empty() {
            needs.push(LinesGitHubNeed {
                step: LinesNeedStep::Accept,
                url: url.clone(),
                account: Some(item.account.clone()),
                permissions: listed(waiting),
            });
        }
    }
    needs
}

/// A 403 in words the line can act on. GitHub names the permissions an endpoint takes in
/// `x-accepted-github-permissions`: sets split by `;`, members of one set by `,`.
pub(crate) fn explain(hub: &Hub, repo: &str, error: Error) -> Error {
    if error.status() != Some(403) {
        return error;
    }
    let accepted = error.detail::<Accepted>().map_or("", |a| a.0.as_str());
    let granted = hub
        .app
        .store
        .data()
        .installations
        .iter()
        .find(|i| i.repositories.iter().any(|r| r.full_name == repo))
        .and_then(|i| i.permissions.clone());
    let Some(granted) = granted else { return error };
    let gaps: Vec<Vec<(&str, &str)>> = accepted
        .split(';')
        .filter_map(|set| {
            let members: Vec<_> = set
                .split(',')
                .filter_map(|item| item.trim().split_once('='))
                .collect();
            (!members.is_empty()).then(|| {
                members
                    .into_iter()
                    .filter(|(name, level)| !has(&granted, name, level))
                    .collect()
            })
        })
        .collect();
    let Some(first) = gaps.first() else {
        return error;
    };
    if gaps.iter().any(Vec::is_empty) {
        return error;
    }
    // The settings page reads the App again the next time it opens.
    hub.app.store.data().refreshed_at = 0;
    let names: Vec<_> = first
        .iter()
        .map(|(name, level)| format!("{name} ({level})"))
        .collect();
    Error::invalid(format!(
        "Flecten's GitHub App does not have the permission {} for {repo} yet. The person grants it in Lines settings, under GitHub. Tell them.",
        names.join(", ")
    ))
}
