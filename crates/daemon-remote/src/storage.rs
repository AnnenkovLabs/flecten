//! `<profile>/remote`: the settings, the secrets and the paired devices.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use fl_base::redact::{SecretGuard, register_secret};
use fl_base::{Abort, BoxFuture, Error, Result, Serializer, fs, json, time};
use fl_proto_services::remote::{
    CloudflareMode, REMOTE_DEFAULT_PORT, RemotePushSubscription, RemoteSettingsPatch,
};
use fl_proto_services::server::SharedProject;
use serde::{Deserialize, Serialize};

use crate::http::lock;
use crate::web_push::{Vapid, generate_vapid};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Cloudflare {
    pub mode: Mode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hostname: Option<String>,
}

/// `CloudflareMode` with `off` as the default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Mode {
    #[default]
    Off,
    Quick,
    Named,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Config {
    pub enabled: bool,
    pub port: u16,
    pub lan: bool,
    pub keep_awake: bool,
    pub background: bool,
    pub tailscale: bool,
    pub cloudflare: Cloudflare,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: false,
            port: REMOTE_DEFAULT_PORT,
            lan: false,
            keep_awake: true,
            background: false,
            tailscale: false,
            cloudflare: Cloudflare::default(),
        }
    }
}

impl Config {
    fn apply(&self, patch: &RemoteSettingsPatch) -> Self {
        let mut next = self.clone();
        next.enabled = patch.enabled.unwrap_or(next.enabled);
        next.lan = patch.lan.unwrap_or(next.lan);
        next.keep_awake = patch.keep_awake.unwrap_or(next.keep_awake);
        next.background = patch.background.unwrap_or(next.background);
        next.tailscale = patch.tailscale.unwrap_or(next.tailscale);
        if let Some(cloudflare) = &patch.cloudflare {
            next.cloudflare = Cloudflare {
                mode: match cloudflare.mode {
                    CloudflareMode::Off => Mode::Off,
                    CloudflareMode::Quick => Mode::Quick,
                    CloudflareMode::Named => Mode::Named,
                },
                hostname: cloudflare.hostname.clone(),
            };
        }
        next
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Secrets {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vapid: Option<Vapid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cloudflare_token: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Layout {
    Phone,
    Browser,
}

/// The only kind a device record names: a computer linked to this server.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Kind {
    Computer,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Device {
    pub id: String,
    pub label: String,
    pub created_at: String,
    pub last_seen_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<Layout>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<Kind>,
    pub secret_hash: String,
    /// What a linked computer last offered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shared: Option<Vec<SharedProject>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub push: Option<RemotePushSubscription>,
}

impl Device {
    fn is_valid(&self) -> bool {
        (1..=64).contains(&self.id.len())
            && (1..=80).contains(&self.label.chars().count())
            && time::is_utc_datetime(&self.created_at)
            && time::is_utc_datetime(&self.last_seen_at)
            && self.secret_hash.len() == 64
            && self.secret_hash.bytes().all(|b| b.is_ascii_hexdigit())
    }
}

#[derive(Default)]
struct Data {
    config: Config,
    secrets: Secrets,
    devices: Vec<Device>,
    guards: HashMap<String, SecretGuard>,
}

pub(crate) struct Storage {
    pub profile: PathBuf,
    dir: PathBuf,
    data: Arc<Mutex<Data>>,
    writes: Serializer,
}

fn load<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    let Some(bytes) = fs::read_optional(path, 16 * 1024 * 1024)? else {
        return Ok(None);
    };
    let broken = || Error::invalid(format!("{} is not valid", path.display()));
    let value = json::parse(&String::from_utf8_lossy(&bytes)).map_err(|_| broken())?;
    fl_base::json::from_value(value)
        .map(Some)
        .map_err(|_| broken())
}

impl Data {
    fn protect(&mut self, value: &str) {
        if !value.is_empty() && !self.guards.contains_key(value) {
            self.guards.insert(value.to_owned(), register_secret(value));
        }
    }
}

impl Storage {
    pub(crate) fn open(profile: &Path) -> Result<Self> {
        let dir = profile.join("remote");
        let config = load::<Config>(&dir.join("config.json"))?.unwrap_or_else(|| Config {
            cloudflare: Cloudflare {
                mode: Mode::Quick,
                hostname: None,
            },
            ..Config::default()
        });
        let secrets: Secrets = load(&dir.join("secrets.json"))?.unwrap_or_default();
        let devices: Vec<Device> = load(&dir.join("devices.json"))?.unwrap_or_default();
        if config.port == 0 || !devices.iter().all(Device::is_valid) {
            return Err(Error::invalid("the remote control files are not valid"));
        }
        let mut data = Data {
            config,
            secrets,
            devices,
            guards: HashMap::new(),
        };
        let known: Vec<String> = data
            .secrets
            .vapid
            .iter()
            .map(|vapid| vapid.private_key.clone())
            .chain(data.secrets.cloudflare_token.clone())
            .chain(
                data.devices
                    .iter()
                    .filter_map(|device| device.push.as_ref())
                    .flat_map(|push| [push.endpoint.clone(), push.keys.auth.clone()]),
            )
            .collect();
        for value in known {
            data.protect(&value);
        }
        Ok(Self {
            profile: profile.to_owned(),
            dir,
            data: Arc::new(Mutex::new(data)),
            writes: Serializer::new(),
        })
    }

    pub(crate) fn config(&self) -> Config {
        lock(&self.data).config.clone()
    }

    pub(crate) fn secrets(&self) -> Secrets {
        lock(&self.data).secrets.clone()
    }

    pub(crate) fn devices(&self) -> Vec<Device> {
        lock(&self.data).devices.clone()
    }

    pub(crate) fn device(&self, id: &str) -> Option<Device> {
        lock(&self.data)
            .devices
            .iter()
            .find(|device| device.id == id)
            .cloned()
    }

    /// Changes the list in memory; `save_devices` writes it.
    pub(crate) fn add_device(&self, device: Device) {
        lock(&self.data).devices.push(device);
    }

    pub(crate) fn remove_device(&self, id: &str) {
        lock(&self.data).devices.retain(|device| device.id != id);
    }

    pub(crate) fn update_device(&self, id: &str, change: impl FnOnce(&mut Device)) {
        if let Some(device) = lock(&self.data)
            .devices
            .iter_mut()
            .find(|device| device.id == id)
        {
            change(device);
        }
    }

    /// Masks a value in logs for as long as remote control runs.
    pub(crate) fn protect(&self, value: &str) {
        lock(&self.data).protect(value);
    }

    pub(crate) fn close(&self) -> BoxFuture<'static, ()> {
        let settled = self.writes.settled();
        let data = Arc::clone(&self.data);
        Box::pin(async move {
            settled.await;
            lock(&data).guards.clear();
        })
    }

    pub(crate) async fn change(&self, patch: &RemoteSettingsPatch) -> Result<()> {
        let config = self.config().apply(patch);
        let token = patch.cloudflare.as_ref().and_then(|c| c.token.clone());
        let secrets = {
            let mut data = lock(&self.data);
            let missing = config.enabled && data.secrets.vapid.is_none();
            if token.is_some() || missing {
                if let Some(token) = &token {
                    data.secrets.cloudflare_token = Some(token.clone());
                    data.protect(token);
                }
                if missing {
                    let vapid = generate_vapid()?;
                    data.protect(&vapid.private_key);
                    data.secrets.vapid = Some(vapid);
                }
                true
            } else {
                false
            }
        };
        if secrets {
            self.save("secrets.json", |data| serde_json::to_string(&data.secrets))
                .await?;
        }
        let written = config.clone();
        self.save("config.json", move |_| serde_json::to_string(&written))
            .await?;
        lock(&self.data).config = config;
        Ok(())
    }

    pub(crate) fn save_devices(&self) -> BoxFuture<'static, Result<()>> {
        self.save("devices.json", |data| serde_json::to_string(&data.devices))
    }

    /// Writes in the order of the calls; the content is taken when the turn comes.
    fn save(
        &self,
        name: &'static str,
        content: impl FnOnce(&Data) -> serde_json::Result<String> + Send + 'static,
    ) -> BoxFuture<'static, Result<()>> {
        let path = self.dir.join(name);
        let data = Arc::clone(&self.data);
        let work = async move {
            let text = content(&lock(&data)).map_err(|_| Error::internal("cannot serialize"))?;
            fs::write_atomic(
                &path,
                format!("{text}\n").into_bytes(),
                Some(0o600),
                &Abort::new(),
            )
            .await
        };
        self.writes
            .run("remote write", Box::pin(work), &Abort::new())
    }
}
