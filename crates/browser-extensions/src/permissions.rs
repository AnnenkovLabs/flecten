//! What a manifest asks for, as data, and the English the runtime says for it (the window has its
//! own). An empty text is not worth a line.

use std::collections::BTreeSet;

use fl_base::utf16;
use fl_proto_services::browser_extensions::ExtensionPermission;
use indexmap::IndexSet;

const WORDS: &[(&str, &str)] = &[
    (
        "activeTab",
        "Use the current tab when you click the extension",
    ),
    ("alarms", ""),
    ("bookmarks", "Read and change your bookmarks"),
    ("browsingData", "Delete browsing data"),
    ("clipboardRead", "Read what you copied"),
    ("clipboardWrite", "Change the clipboard"),
    ("contentSettings", "Change what sites are allowed to do"),
    ("contextMenus", ""),
    ("menus", ""),
    ("cookies", "Read and change cookies"),
    (
        "debugger",
        "Debug pages, with full access to everything in them",
    ),
    ("declarativeNetRequest", "Block or change network requests"),
    (
        "declarativeNetRequestFeedback",
        "See which requests it blocked",
    ),
    ("desktopCapture", "Record the screen"),
    ("downloads", "Manage downloads"),
    // Not a manifest name: `file:` patterns among the sites.
    ("files", "Read and change data on files on this computer"),
    ("fontSettings", "Change font settings"),
    ("geolocation", "Know your location"),
    ("history", "Read and change your browsing history"),
    ("identity", "Know your account identity"),
    ("idle", ""),
    ("management", "Manage your other extensions"),
    (
        "nativeMessaging",
        "Talk to programs installed on this computer",
    ),
    ("notifications", "Show notifications"),
    ("offscreen", ""),
    ("pageCapture", "Save copies of pages"),
    ("privacy", "Change privacy settings"),
    ("proxy", "Control which proxy your traffic goes through"),
    ("scripting", "Run scripts on the sites it can access"),
    ("search", ""),
    ("sidePanel", ""),
    ("storage", ""),
    ("tabCapture", "Record tabs"),
    ("tabGroups", ""),
    ("tabs", "See your open tabs and their addresses"),
    ("theme", "Change the browser's theme"),
    ("topSites", "See your most visited sites"),
    ("unlimitedStorage", "Store much data in the browser"),
    ("userScripts", "Run scripts that are added to it"),
    ("webNavigation", "See which pages you visit"),
    ("webRequest", "See your network requests"),
    (
        "webRequestAuthProvider",
        "Answer sign-in requests of servers",
    ),
    ("webRequestFilterResponse", "Change what servers send"),
];
const SHOWN_HOSTS: usize = 8;

fn known(id: &str) -> Option<&'static str> {
    WORDS.iter().find(|word| word.0 == id).map(|word| word.1)
}

/// The host of a match pattern, or `*` when the pattern covers every site.
fn host(pattern: &str) -> Option<&str> {
    if pattern == "<all_urls>" {
        return Some("*");
    }
    let (_, rest) = pattern.split_once("://")?;
    rest.split('/').next()
}

fn plain(id: &str) -> ExtensionPermission {
    ExtensionPermission {
        id: id.to_owned(),
        sites: None,
        more: None,
    }
}

/// Site access first, then the rest in the manifest's order. `patterns` are the host permissions
/// and the sites of the content scripts.
pub fn permissions_of(permissions: &[&str], patterns: &[&str]) -> Vec<ExtensionPermission> {
    let mut hosts = BTreeSet::new();
    let mut ids = IndexSet::new();
    let mut patterns = patterns.to_vec();
    for &permission in permissions.iter().filter(|name| !name.is_empty()) {
        // Manifest V2 lists sites among the permissions.
        if permission == "<all_urls>" || permission.contains("://") {
            patterns.push(permission);
            continue;
        }
        // Names that allow what another one already says.
        let id = match permission {
            "declarativeNetRequestWithHostAccess" | "webRequestBlocking" => "declarativeNetRequest",
            other => other,
        };
        if known(id) != Some("") {
            ids.insert(utf16::head(id, 200).to_owned());
        }
    }
    let mut files = false;
    for pattern in patterns {
        if pattern.starts_with("file:") {
            files = true;
        } else if let Some(name) = host(pattern).filter(|name| !name.is_empty()) {
            hosts.insert(utf16::head(name, 253).to_owned());
        }
    }
    let mut list = Vec::new();
    if hosts.contains("*") {
        list.push(plain("sites"));
    } else if !hosts.is_empty() {
        let more = hosts.len().saturating_sub(SHOWN_HOSTS);
        list.push(ExtensionPermission {
            sites: Some(hosts.into_iter().take(SHOWN_HOSTS).collect()),
            more: (more > 0).then_some(more),
            ..plain("sites")
        });
    }
    if files {
        list.push(plain("files"));
    }
    list.extend(ids.iter().map(|id| plain(id)));
    list.truncate(200);
    list
}

fn words(permission: &ExtensionPermission) -> String {
    let id = permission.id.as_str();
    if id != "sites" {
        return match known(id).filter(|text| !text.is_empty()) {
            Some(text) => text.to_owned(),
            None => format!("Use \"{id}\""),
        };
    }
    let Some(sites) = &permission.sites else {
        return "Read and change data on all websites".into();
    };
    let more = permission
        .more
        .map(|more| format!(" and {more} more"))
        .unwrap_or_default();
    format!("Read and change data on {}{more}", sites.join(", "))
}

/// The lines the agent and the approval question read, each once.
pub fn permission_words(list: &[ExtensionPermission]) -> Vec<String> {
    let lines: IndexSet<String> = list
        .iter()
        .map(|permission| utf16::head(&words(permission), 300).to_owned())
        .collect();
    lines.into_iter().collect()
}

fn total(permission: &ExtensionPermission) -> usize {
    permission.sites.as_ref().map_or(0, Vec::len) + permission.more.unwrap_or(0)
}

/// What `now` asks for that `before` did not; more sites count as something new.
pub fn added_permissions(
    now: &[ExtensionPermission],
    before: &[ExtensionPermission],
) -> Vec<ExtensionPermission> {
    let new = |permission: &&ExtensionPermission| {
        let Some(had) = before.iter().find(|other| other.id == permission.id) else {
            return true;
        };
        // Only sites can grow, and nothing is more than every site.
        let Some(old) = had.sites.as_ref().filter(|_| permission.id == "sites") else {
            return false;
        };
        let Some(sites) = &permission.sites else {
            return true;
        };
        // shortcut: past 8 sites only the count is kept, so one hidden site swapped for another is
        // not seen; keep the whole list in the record if that matters.
        total(permission) > total(had) || sites.iter().any(|site| !old.contains(site))
    };
    now.iter().filter(new).cloned().collect()
}
