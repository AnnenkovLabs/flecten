//! Makes one browser's package loadable in the other by changing its manifest.

use std::fs;
use std::path::Path;

use fl_base::{Error, Result};
use fl_proto_services::browser_extensions::BrowserMode;
use serde_json::{Map, Value, json};

use crate::manifest::Manifest;

/// Permissions that only one of the two has; a package that requires one cannot move over.
const ONLY_CHROME: &[&str] = &[
    "debugger",
    "declarativeContent",
    "desktopCapture",
    "documentScan",
    "fileBrowserHandler",
    "fileSystemProvider",
    "gcm",
    "loginState",
    "offscreen",
    "pageCapture",
    "platformKeys",
    "printerProvider",
    "printing",
    "processes",
    "readingList",
    "sidePanel",
    "tabCapture",
    "tts",
    "ttsEngine",
    "vpnProvider",
    "wallpaper",
    "webAuthenticationProxy",
];
const ONLY_FIREFOX: &[&str] = &[
    "browserSettings",
    "captivePortal",
    "contextualIdentities",
    "dns",
    "find",
    "menus",
    "pkcs11",
    "theme",
    "webRequestBlocking",
    "webRequestFilterResponse",
];
/// Top-level manifest keys Firefox reads; the rest is dropped.
const FIREFOX_KEYS: &[&str] = &[
    "action",
    "applications",
    "author",
    "background",
    "browser_action",
    "browser_specific_settings",
    "chrome_settings_overrides",
    "chrome_url_overrides",
    "commands",
    "content_scripts",
    "content_security_policy",
    "declarative_net_request",
    "default_locale",
    "description",
    "devtools_page",
    "homepage_url",
    "host_permissions",
    "icons",
    "incognito",
    "manifest_version",
    "name",
    "omnibox",
    "optional_host_permissions",
    "optional_permissions",
    "options_page",
    "options_ui",
    "page_action",
    "permissions",
    "short_name",
    "version",
    "web_accessible_resources",
];

pub(crate) fn adaptable(manifest: &Manifest, to: BrowserMode) -> bool {
    // Chrome no longer runs Manifest V2.
    if to == BrowserMode::Devtools && manifest.version_number() != 3 {
        return false;
    }
    !manifest.permissions().any(|permission| match to {
        BrowserMode::Devtools => ONLY_FIREFOX.contains(&permission),
        BrowserMode::Browse => {
            ONLY_CHROME.contains(&permission)
                || permission.starts_with("enterprise.")
                || permission.starts_with("system.")
        }
    })
}

fn object(value: Option<&Value>) -> Map<String, Value> {
    value
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

fn for_firefox(manifest: &Manifest, key: &str) -> Map<String, Value> {
    let raw = manifest.raw();
    let mut settings = object(raw.get("browser_specific_settings"));
    let mut out: Map<String, Value> = raw
        .into_iter()
        .filter(|(name, _)| FIREFOX_KEYS.contains(&name.as_str()))
        .collect();
    let id = manifest
        .gecko_id()
        .map_or_else(|| format!("{key}@adapted.flecten"), str::to_owned);
    let mut gecko = object(settings.get("gecko"));
    gecko.insert("id".into(), id.into());
    settings.insert("gecko".into(), gecko.into());
    out.insert("browser_specific_settings".into(), settings.into());
    if let Some(worker) = manifest.service_worker() {
        let mut background = object(out.get("background"));
        background.shift_remove("service_worker");
        background.insert("scripts".into(), json!([worker]));
        out.insert("background".into(), background.into());
    }
    // Firefox refuses an extension that asks for `split`.
    if out.get("incognito") == Some(&json!("split")) {
        out.shift_remove("incognito");
    }
    let page = out.shift_remove("options_page");
    if let Some(page) = page.filter(|page| page.as_str() != Some(""))
        && !out.contains_key("options_ui")
    {
        out.insert(
            "options_ui".into(),
            json!({ "page": page, "open_in_tab": true }),
        );
    }
    out
}

/// Chrome runs one worker file, so several background scripts are pulled in by a new one.
fn worker(folder: &Path, manifest: &Manifest) -> Result<Option<Map<String, Value>>> {
    let scripts = manifest.scripts().unwrap_or_default();
    if manifest.service_worker().is_some() || scripts.is_empty() {
        return Ok(None);
    }
    let mut background = object(manifest.raw().get("background"));
    background.shift_remove("scripts");
    let file = if let [only] = scripts.as_slice() {
        (*only).to_owned()
    } else {
        let paths = scripts.iter().map(|script| {
            let root = if script.starts_with('/') { "" } else { "/" };
            Value::from(format!("{root}{script}")).to_string()
        });
        let body = if background.get("type") == Some(&json!("module")) {
            paths
                .map(|path| format!("import {path};"))
                .collect::<Vec<_>>()
                .join("\n")
        } else {
            format!("importScripts({});", paths.collect::<Vec<_>>().join(", "))
        };
        let path = folder.join("flecten-worker.js");
        fs::write(&path, format!("{body}\n"))
            .map_err(|error| Error::file("write", &path, error))?;
        "flecten-worker.js".to_owned()
    };
    background.insert("service_worker".into(), file.into());
    Ok(Some(background))
}

fn for_chrome(folder: &Path, manifest: &Manifest) -> Result<Map<String, Value>> {
    let mut out = manifest.raw();
    out.shift_remove("browser_specific_settings");
    out.shift_remove("applications");
    if let Some(background) = worker(folder, manifest)? {
        out.insert("background".into(), background.into());
    }
    // Lets its pages open in the chat's separate (incognito-like) browser context.
    out.insert("incognito".into(), "split".into());
    Ok(out)
}

pub(crate) fn write_manifest(folder: &Path, manifest: Map<String, Value>) -> Result<()> {
    let path = folder.join("manifest.json");
    let text = serde_json::to_string_pretty(&manifest)?;
    fs::write(&path, text).map_err(|error| Error::file("write", &path, error))
}

/// Rewrites the manifest of a copy; `key` names the extension when it has no Firefox id.
pub(crate) fn adapt(folder: &Path, to: BrowserMode, key: &str) -> Result<()> {
    let manifest = Manifest::read(folder)?;
    let out = match to {
        BrowserMode::Browse => for_firefox(&manifest, key),
        BrowserMode::Devtools => for_chrome(folder, &manifest)?,
    };
    write_manifest(folder, out)
}
