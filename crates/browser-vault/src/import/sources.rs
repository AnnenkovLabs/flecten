//! The profiles of the installed browsers. Reads names and file times only.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use fl_base::strings::trim;
use fl_base::time::epoch_ms;
use fl_proto_services::browser::{LoginAccess, LoginSource};
use serde_json::Value;

use super::locations::{Browser, Root, browser_roots};
use crate::host::{Host, System};

pub(super) const SAFARI: &str = "safari";
pub(super) const CHROMIUM_LOGIN_FILES: [&str; 2] = ["Login Data", "Login Data For Account"];

pub(super) struct Profile {
    pub source: LoginSource,
    pub browser: &'static Browser,
    pub root: PathBuf,
    pub dir: PathBuf,
}

/// The settings of a Chromium browser; `Null` when they cannot be read.
pub(super) fn local_state(root: &Path) -> Value {
    let text = std::fs::read(root.join("Local State")).unwrap_or_default();
    serde_json::from_slice(&text).unwrap_or_default()
}

/// Where a Chromium profile keeps cookies: newer versions moved them under `Network`.
pub(super) fn chromium_cookie_files(dir: &Path) -> [PathBuf; 2] {
    [dir.join("Network").join("Cookies"), dir.join("Cookies")]
}

fn last_written(paths: impl IntoIterator<Item = PathBuf>) -> Option<SystemTime> {
    let times = paths
        .into_iter()
        .filter_map(|path| std::fs::metadata(path).ok()?.modified().ok());
    times.max()
}

struct Named<'a> {
    key: &'a str,
    dir: PathBuf,
    name: &'a str,
}

fn profile(
    root: &Root,
    named: Named,
    files: impl IntoIterator<Item = PathBuf>,
    is_blocked: bool,
) -> Option<(SystemTime, Profile)> {
    let used = last_written(files)?;
    let access = if is_blocked {
        LoginAccess::Blocked
    } else {
        LoginAccess::Ready
    };
    let profile = Profile {
        source: LoginSource {
            id: format!("{}:{}", root.id, named.key),
            browser: root.name.clone(),
            profile: named.name.to_owned(),
            used_at: Some(epoch_ms(used)),
            cookies: access,
            passwords: access,
        },
        browser: root.browser,
        root: root.dir.clone(),
        // Firefox can reach one profile through its old and its new folder.
        dir: fl_base::paths::real_path(&named.dir).unwrap_or(named.dir),
    };
    Some((used, profile))
}

fn chromium_profiles(root: &Root, host: &Host) -> Vec<(SystemTime, Profile)> {
    let state = local_state(&root.dir);
    // Windows Chrome locks newer entries to itself; the export file is the way in.
    let app_bound = state["os_crypt"]["app_bound_encrypted_key"]
        .as_str()
        .unwrap_or_default();
    let is_blocked = host.system == System::Windows && !app_bound.is_empty();
    let known = state["profile"]["info_cache"].as_object();
    let names = known
        .into_iter()
        .flatten()
        .map(|(key, info)| (key.as_str(), info["name"].as_str()));
    let mut names: Vec<(&str, Option<&str>)> = names.collect();
    if names.is_empty() {
        names.push(("Default", None));
    }
    // Opera keeps its one profile in the root itself.
    if !names.iter().any(|(key, _)| *key == ".") {
        names.push((".", None));
    }
    let is_folder_name = |key: &str| Path::new(key).file_name().is_some_and(|name| name == key);
    let profiles = names
        .into_iter()
        .filter(|(key, _)| *key == "." || is_folder_name(key));
    let profiles = profiles.filter_map(|(key, name)| {
        let dir = root.dir.join(key);
        let mut files = chromium_cookie_files(&dir).to_vec();
        files.extend(CHROMIUM_LOGIN_FILES.map(|file| dir.join(file)));
        let name = name.unwrap_or(if key == "." { "Default" } else { key });
        profile(root, Named { key, dir, name }, files, is_blocked)
    });
    profiles.collect()
}

/// The `[Profile...]` sections of `profiles.ini`.
fn ini_profiles(text: &str) -> Vec<Vec<(&str, &str)>> {
    let mut sections: Vec<(&str, Vec<(&str, &str)>)> = Vec::new();
    for line in text.lines().map(trim) {
        if let Some(title) = line
            .strip_prefix('[')
            .and_then(|line| line.strip_suffix(']'))
        {
            sections.push((title, Vec::new()));
        } else if let (Some((key, value)), Some((_, values))) =
            (line.split_once('='), sections.last_mut())
        {
            values.push((key, value));
        }
    }
    let profiles = sections
        .into_iter()
        .filter(|(title, _)| title.starts_with("Profile"));
    profiles.map(|(_, values)| values).collect()
}

fn firefox_profiles(root: &Root) -> Vec<(SystemTime, Profile)> {
    let text = std::fs::read(root.dir.join("profiles.ini")).unwrap_or_default();
    let text = fl_base::strings::lossy(text);
    let profiles = ini_profiles(&text).into_iter().filter_map(|section| {
        let value = |wanted: &str| {
            section
                .iter()
                .rev()
                .find(|(key, _)| *key == wanted)
                .map(|(_, value)| *value)
        };
        let key = value("Path").filter(|path| !path.is_empty())?;
        // An absolute path replaces the folder it is joined to.
        let dir = if value("IsRelative") == Some("0") {
            PathBuf::from(key)
        } else {
            root.dir.join(key)
        };
        let files = ["cookies.sqlite", "logins.json"].map(|file| dir.join(file));
        let folder = Path::new(key)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(key);
        let name = value("Name").unwrap_or(folder);
        profile(root, Named { key, dir, name }, files, false)
    });
    profiles.collect()
}

/// Installed profiles, most recently used first.
pub(super) fn profiles(host: &Host) -> Vec<Profile> {
    let mut seen = HashSet::new();
    let found = browser_roots(host).into_iter().flat_map(|root| {
        if root.browser.is_firefox() {
            firefox_profiles(&root)
        } else {
            chromium_profiles(&root, host)
        }
    });
    let mut found: Vec<_> = found
        .filter(|(_, profile)| seen.insert(profile.dir.clone()))
        .collect();
    found.sort_by_key(|(used, _)| std::cmp::Reverse(*used));
    found.into_iter().map(|(_, profile)| profile).collect()
}

/// Safari, which can only be named: it lets no other program read its logins.
pub(super) fn safari(host: &Host) -> Option<LoginSource> {
    if host.system != System::MacOs || !host.home.join("Library/Safari").exists() {
        return None;
    }
    Some(LoginSource {
        id: SAFARI.to_owned(),
        browser: "Safari".to_owned(),
        profile: "Default".to_owned(),
        used_at: None,
        cookies: LoginAccess::Blocked,
        passwords: LoginAccess::Blocked,
    })
}
