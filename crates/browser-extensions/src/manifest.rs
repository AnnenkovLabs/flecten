//! `manifest.json`: read as Chrome reads it, checked, and described for lists and questions.

use std::fs;
use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use fl_base::{Error, Result, utf16};
use fl_proto_services::browser_extensions::{BrowserMode, ExtensionPermission};
use serde_json::{Map, Value};

use crate::links::entry_path;
use crate::manifest_check::check;
use crate::permissions::permissions_of;

const ICON_CHARS: usize = 200_000;
/// Above this a file of a package is not read for its name or icon.
const MAX_FILE: u64 = 4 * 1024 * 1024;

/// A checked manifest. The accessors rely on the checks of `Manifest::check`.
#[derive(Debug, Clone)]
pub(crate) struct Manifest(Value);

/// Chrome allows comments and a byte order mark in its JSON files.
pub(crate) fn parse_loose_json(text: &str) -> Result<Value> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text
        .strip_prefix('\u{feff}')
        .unwrap_or(text)
        .chars()
        .peekable();
    let mut in_string = false;
    while let Some(character) = rest.next() {
        if in_string {
            out.push(character);
            match character {
                '\\' => out.extend(rest.next()),
                '"' => in_string = false,
                _ => {}
            }
        } else if character == '/' && rest.peek() == Some(&'/') {
            while rest.peek().is_some_and(|&next| next != '\n') {
                rest.next();
            }
        } else if character == '/' && rest.peek() == Some(&'*') {
            rest.next();
            let mut star = false;
            for next in rest.by_ref() {
                if star && next == '/' {
                    break;
                }
                star = next == '*';
            }
        } else {
            out.push(character);
            in_string = character == '"';
        }
    }
    Ok(serde_json::from_str(&out)?)
}

fn read_limited(path: &Path) -> Option<Vec<u8>> {
    let size = fs::metadata(path).ok().filter(|meta| meta.is_file())?.len();
    (size <= MAX_FILE).then(|| fs::read(path).ok())?
}

impl Manifest {
    pub(crate) fn check(value: Value) -> Result<Self> {
        check(&value)
            .map_err(|error| Error::invalid(format!("manifest.json is not usable: {error}")))?;
        Ok(Self(value))
    }

    /// The manifest of a folder, and the whole document as it is written.
    pub(crate) fn read(folder: &Path) -> Result<Self> {
        let bytes = read_limited(&folder.join("manifest.json")).ok_or_else(|| {
            Error::invalid("There is no manifest.json, so this is not an extension.")
        })?;
        Self::check(parse_loose_json(&String::from_utf8_lossy(&bytes))?)
    }

    pub(crate) fn raw(&self) -> Map<String, Value> {
        self.0.as_object().cloned().unwrap_or_default()
    }

    fn string(&self, key: &str) -> Option<&str> {
        self.0.get(key)?.as_str()
    }

    pub(crate) fn version_number(&self) -> u64 {
        self.0["manifest_version"].as_f64().unwrap_or(0.0) as u64
    }

    pub(crate) fn permissions(&self) -> impl Iterator<Item = &str> {
        let list = self.0["permissions"].as_array().into_iter().flatten();
        list.filter_map(Value::as_str)
    }

    /// Host permissions and the sites of the content scripts.
    pub(crate) fn patterns(&self) -> impl Iterator<Item = &str> {
        let hosts = self.0["host_permissions"].as_array().into_iter().flatten();
        let scripts = self.0["content_scripts"].as_array().into_iter().flatten();
        let matches = scripts.flat_map(|script| script["matches"].as_array().into_iter().flatten());
        hosts.chain(matches).filter_map(Value::as_str)
    }

    pub(crate) fn gecko_id(&self) -> Option<&str> {
        ["browser_specific_settings", "applications"]
            .iter()
            .find_map(|key| self.0.get(*key)?.get("gecko")?.get("id")?.as_str())
    }

    pub(crate) fn scripts(&self) -> Option<Vec<&str>> {
        let list = self.0.get("background")?.get("scripts")?.as_array()?;
        Some(list.iter().filter_map(Value::as_str).collect())
    }

    pub(crate) fn service_worker(&self) -> Option<&str> {
        let path = self.0.get("background")?.get("service_worker")?.as_str()?;
        (!path.is_empty()).then_some(path)
    }

    /// For a folder: add-ons only Firefox can run go to `browse`, everything else to `devtools`.
    pub(crate) fn folder_mode(&self) -> BrowserMode {
        let firefox = self.gecko_id().is_some()
            && self.scripts().is_some()
            && self.service_worker().is_none();
        if self.version_number() == 2 || firefox {
            BrowserMode::Browse
        } else {
            BrowserMode::Devtools
        }
    }

    fn action(&self) -> Option<&Value> {
        ["action", "browser_action", "page_action"]
            .iter()
            .find_map(|key| self.0.get(*key))
    }
}

/// `__MSG_key__` texts come from the default locale's message file.
fn localized(folder: &Path, manifest: &Manifest, value: &str) -> String {
    let Some(key) = value
        .strip_prefix("__MSG_")
        .and_then(|rest| rest.strip_suffix("__"))
    else {
        return value.to_owned();
    };
    // A missing message file leaves the key names, which still identify the extension.
    let message = (|| {
        let locale = manifest.string("default_locale")?;
        let path = entry_path(folder, &format!("_locales/{locale}/messages.json")).ok()?;
        let text = String::from_utf8_lossy(&read_limited(&path)?).into_owned();
        let all = parse_loose_json(&text).ok()?;
        let wanted = key.to_lowercase();
        let found = all
            .as_object()?
            .iter()
            .find(|(name, _)| name.to_lowercase() == wanted)?;
        Some(found.1.get("message")?.as_str()?.to_owned())
    })();
    message.unwrap_or_else(|| key.to_owned())
}

fn icon(folder: &Path, manifest: &Manifest) -> Option<String> {
    let action_icon = manifest
        .action()
        .and_then(|action| action.get("default_icon"));
    let set = manifest
        .0
        .get("icons")
        .or(action_icon)
        .and_then(Value::as_object);
    // The largest one up to 128px, which is sharp in a list and small enough to send.
    let mut sized: Vec<(f64, &str)> = set
        .into_iter()
        .flatten()
        .filter_map(|(size, path)| Some((size.parse().unwrap_or(f64::MAX), path.as_str()?)))
        .collect();
    sized.sort_by(|a, b| a.0.total_cmp(&b.0));
    let path = sized
        .iter()
        .rev()
        .find(|item| item.0 <= 128.0)
        .or(sized.first())
        .map(|item| item.1)
        .or_else(|| action_icon.and_then(Value::as_str))?;
    let extension = Path::new(path).extension()?.to_str()?.to_ascii_lowercase();
    let mime = match extension.as_str() {
        "png" => "image/png",
        "svg" => "image/svg+xml",
        _ => return None,
    };
    let file = entry_path(folder, path.strip_prefix('/').unwrap_or(path)).ok()?;
    let data = format!(
        "data:{mime};base64,{}",
        STANDARD.encode(read_limited(&file)?)
    );
    (data.len() <= ICON_CHARS).then_some(data)
}

/// What lists and the approval question show, plus the pages that can be opened.
pub(crate) struct Description {
    pub name: String,
    pub version: String,
    pub description: String,
    pub permissions: Vec<ExtensionPermission>,
    pub popup: Option<String>,
    pub options: Option<String>,
    pub icon: Option<String>,
}

pub(crate) fn describe(folder: &Path, manifest: &Manifest) -> Description {
    let localized =
        |value: &str, limit| utf16::head(&localized(folder, manifest, value), limit).to_owned();
    let page = |path: Option<&str>| {
        let path = path?;
        let path = path.strip_prefix('/').unwrap_or(path);
        (!path.is_empty()).then(|| path.to_owned())
    };
    let popup = manifest
        .action()
        .and_then(|a| a.get("default_popup")?.as_str());
    let options = manifest
        .0
        .get("options_ui")
        .and_then(|ui| ui.get("page")?.as_str());
    Description {
        name: localized(manifest.string("name").unwrap_or_default(), 200),
        version: utf16::head(manifest.string("version").unwrap_or_default(), 60).to_owned(),
        description: localized(manifest.string("description").unwrap_or_default(), 1_000),
        permissions: permissions_of_manifest(manifest),
        popup: page(popup),
        options: page(options.or_else(|| manifest.string("options_page"))),
        icon: icon(folder, manifest),
    }
}

fn permissions_of_manifest(manifest: &Manifest) -> Vec<ExtensionPermission> {
    permissions_of(
        &manifest.permissions().collect::<Vec<_>>(),
        &manifest.patterns().collect::<Vec<_>>(),
    )
}
