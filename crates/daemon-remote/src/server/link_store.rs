//! The link of this computer: public facts in `link/link.json`, the device secret apart in
//! `link/secrets.json`.

use std::fs;
use std::path::{Path, PathBuf};

use fl_base::redact::{SecretGuard, register_secret};
use fl_base::{Abort, BoxFuture, Result, fs::write_atomic, json};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SavedLink {
    pub url: String,
    pub device_id: String,
    #[serde(default)]
    pub server_name: Option<String>,
    #[serde(default)]
    pub server_version: Option<String>,
    /// The server's Lines home, so the desktop can show it before the link is up.
    #[serde(default)]
    pub server_home: Option<String>,
    #[serde(default)]
    pub shared: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Secret {
    device_secret: String,
}

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let text = fs::read_to_string(path).ok()?;
    fl_base::json::from_value(json::parse(&text).ok()?).ok()
}

pub(crate) struct LinkStore {
    dir: PathBuf,
    pub saved: Option<SavedLink>,
    secret: Option<String>,
    masked: Option<SecretGuard>,
}

impl LinkStore {
    pub(crate) fn open(profile: &Path) -> Self {
        let dir = profile.join("link");
        let saved: Option<SavedLink> = read(&dir.join("link.json"));
        let secret: Option<Secret> = read(&dir.join("secrets.json"));
        let mut store = Self {
            dir,
            saved: None,
            secret: None,
            masked: None,
        };
        if let (Some(saved), Some(secret)) = (saved, secret)
            && !saved.device_id.is_empty()
            && !secret.device_secret.is_empty()
        {
            store.masked = Some(register_secret(&secret.device_secret));
            store.saved = Some(saved);
            store.secret = Some(secret.device_secret);
        }
        store
    }

    /// The cookie value of the device, as the server issued it.
    pub(crate) fn cookie(&self) -> Option<String> {
        Some(format!(
            "{}.{}",
            self.saved.as_ref()?.device_id,
            self.secret.as_ref()?
        ))
    }

    /// Keeps a link; `secret` replaces the current one. The files are written by the result.
    pub(crate) fn save(
        &mut self,
        saved: SavedLink,
        secret: Option<String>,
    ) -> BoxFuture<'static, Result<()>> {
        if let Some(secret) = secret {
            self.masked = Some(register_secret(&secret));
            self.secret = Some(secret);
        }
        let secret = self
            .secret
            .clone()
            .map(|device_secret| Secret { device_secret });
        let files = secret.map(|secret| {
            [
                ("secrets.json", serde_json::to_string(&secret)),
                ("link.json", serde_json::to_string(&saved)),
            ]
            .map(|(name, text)| (self.dir.join(name), text.unwrap_or_default()))
        });
        self.saved = Some(saved);
        Box::pin(async move {
            let files =
                files.ok_or_else(|| fl_base::Error::invalid("A link needs a device secret."))?;
            for (path, text) in files {
                let data = format!("{text}\n").into_bytes();
                write_atomic(&path, data, Some(0o600), &Abort::new()).await?;
            }
            Ok(())
        })
    }

    pub(crate) fn forget(&mut self) {
        self.saved = None;
        self.secret = None;
        self.masked = None;
        let _ = fs::remove_dir_all(&self.dir);
    }
}
