//! `~/.config/flamewake.env`: plain KEY=value lines, written by the settings page and readable by a person.

use crate::pen::Lang;
use serde::{Deserialize, Serialize};
use std::{env, fs, io::{self, Write}, path::{Path, PathBuf}};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Model {
    pub provider: String,
    pub model: String,
}

#[derive(Clone, Debug)]
pub struct Settings {
    pub key: String,
    pub model: Option<Model>,
    pub lang: Lang,
    pub usd_per_hour: f64,
    /// Program names whose windows the head never sees.
    pub private: Vec<String>,
    /// Names and words the user often says.
    pub terms: Vec<String>,
    pub talk_key: String,
    pub mic: Option<String>,
    pub calm: bool,
    /// The first evening is over.
    pub met: bool,
    /// Why the file could not be read: then these are the defaults and not what the user chose.
    pub unread: Option<String>,
}

fn config() -> PathBuf {
    env::var_os("FLAMEWAKE_HOME").map(PathBuf::from)
        .unwrap_or_else(|| env::home_dir().unwrap().join(".config")).join("flamewake.env")
}

fn write_private(path: &Path, text: &str) -> io::Result<()> {
    let tmp = path.with_extension(format!("{:x}.tmp", rand::random::<u64>()));
    let mut options = fs::File::options();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.write(true).create_new(true).open(&tmp)?.write_all(text.as_bytes())?;
    fs::rename(tmp, path)
}

fn language(code: &str) -> Option<Lang> {
    match code {
        "ru" => Some(Lang::Ru),
        "uk" => Some(Lang::Uk),
        "en" => Some(Lang::En),
        _ => None,
    }
}

impl Settings {
    /// Missing file or lines: defaults. Environment variables win.
    pub fn load() -> Self {
        let path = config();
        let (file, unread) = match fs::read_to_string(&path) {
            Ok(text) => (text, None),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (String::new(), None),
            Err(e) => (String::new(), Some(format!("{}: {e}", path.display()))),
        };
        let get = |name: &str, default: &str| {
            env::var(name).unwrap_or_else(|_| {
                file.lines().rev().filter_map(|s| s.split_once('='))
                    .find(|(key, _)| *key == name).map_or(default, |(_, v)| v).to_owned()
            })
        };
        let list = |name, default| get(name, default).split(',').map(str::trim)
            .filter(|s| !s.is_empty()).map(String::from).collect();
        let mic = get("FLAMEWAKE_MIC", "");
        Self {
            key: get("FIREWORKS_API_KEY", ""),
            model: serde_json::from_str(&get("FLAMEWAKE_MODEL", "")).ok(),
            lang: language(&get("FLAMEWAKE_LANG", "")).or_else(|| {
                let locale = sys_locale::get_locale()?;
                language(locale.split(['-', '_']).next()?)
            }).unwrap_or(Lang::En),
            usd_per_hour: get("FLAMEWAKE_USD_PER_HOUR", "").parse().unwrap_or(3.0),
            private: list("FLAMEWAKE_PRIVATE", "1password,keepassxc,bitwarden"),
            terms: list("FLAMEWAKE_TERMS", ""),
            talk_key: get("FLAMEWAKE_TALK_KEY", "ControlRight"),
            mic: (!mic.is_empty()).then_some(mic),
            calm: get("FLAMEWAKE_CALM", "0") == "1",
            met: get("FLAMEWAKE_MET", "0") == "1",
            unread,
        }
    }

    /// `name` is the JSON name from docs/ROOM.md. Only the daemon keeps a new key.
    pub fn set(&mut self, name: &str, value: &serde_json::Value) -> Result<(), String> {
        let wrong = || format!("Invalid value for setting {name}.");
        let mut next = self.clone();
        let raw = match name {
            "key" | "talk_key" => {
                let text = value.as_str().ok_or_else(wrong)?.to_owned();
                if name == "talk_key" { next.talk_key = text.clone() }
                text
            }
            "model" => {
                next.model = serde_json::from_value(value.clone()).map_err(|_| wrong())?;
                next.model.as_ref().map(|model| serde_json::to_string(model).unwrap()).unwrap_or_default()
            }
            "lang" => {
                let code = value.as_str().ok_or_else(wrong)?;
                next.lang = language(code).ok_or_else(wrong)?;
                code.to_owned()
            }
            "usd_per_hour" => {
                next.usd_per_hour = value.as_f64().ok_or_else(wrong)?;
                next.usd_per_hour.to_string()
            }
            "terms" | "private" => {
                let items: Vec<String> = serde_json::from_value(value.clone()).map_err(|_| wrong())?;
                let text = items.join(",");
                if name == "terms" { next.terms = items } else { next.private = items }
                text
            }
            "mic" => {
                next.mic = serde_json::from_value(value.clone()).map_err(|_| wrong())?;
                next.mic.clone().unwrap_or_default()
            }
            "calm" | "met" => {
                let on = value.as_bool().ok_or_else(wrong)?;
                if name == "calm" { next.calm = on } else { next.met = on }
                u8::from(on).to_string()
            }
            _ => return Err(format!("Unknown setting {name}.")),
        };
        if name != "model" && raw.contains(char::is_control) {
            return Err(wrong());
        }
        if name == "key" {
            self.key = raw;
            return Ok(());
        }
        let key = format!("FLAMEWAKE_{}", name.to_ascii_uppercase());
        let path = config();
        let error = |e: io::Error| e.to_string();
        fs::create_dir_all(path.parent().unwrap()).map_err(error)?;
        let old = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(error(e)),
        };
        let mut lines: Vec<_> = old.lines().collect();
        let prefix = format!("{key}=");
        let line = format!("{prefix}{raw}");
        if let Some(slot) = lines.iter_mut().rev().find(|s| s.starts_with(&prefix)) {
            *slot = &line;
        } else {
            lines.push(&line);
        }
        write_private(&path, &(lines.join("\n") + "\n")).map_err(error)?;
        *self = next;
        Ok(())
    }
}

/// `~/.local/share/flamewake`, created when missing.
pub fn data() -> PathBuf {
    let path = env::var_os("FLAMEWAKE_HOME").map(PathBuf::from)
        .unwrap_or_else(|| env::home_dir().unwrap().join(".local/share/flamewake"));
    fs::create_dir_all(&path).unwrap();
    path
}
