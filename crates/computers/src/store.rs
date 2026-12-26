//! `<profile>/computers`: the added computers, their secrets and their folder lists.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::redact::{SecretGuard, redact, register_secret};
use fl_base::{Abort, BoxFuture, Error, Result, fs, utf16};
use fl_proto_services::computers::{ComputerProject, ComputerRouteKind};
use fl_proto_services::server::computer_id;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::util::{lock, turn};
use crate::wake::is_mac;

mod projects;

const SNAPSHOT: Duration = Duration::from_secs(60);
const MAX_FILE: u64 = 64 * 1024 * 1024;

/// Secrets by computer, in the order of the file.
type Ordered = Map<String, Value>;

pub(crate) type Log = Arc<dyn Fn(&str) + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub(crate) enum SavedRoute {
    Link { url: String },
    Ssh { host: String, port: u16 },
}

/// The way that worked last.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct LastWay {
    pub(crate) kind: ComputerRouteKind,
    pub(crate) key: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SavedComputer {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) named: bool,
    pub(crate) route: SavedRoute,
    pub(crate) device_id: String,
    #[serde(deserialize_with = "Option::deserialize")]
    pub(crate) version: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub(crate) platform: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub(crate) last_seen_at: Option<String>,
    /// What the computer told by itself, replaced as a whole by each report. Absent in older files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) addresses: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) macs: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) features: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) models: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) last: Option<LastWay>,
}

impl SavedComputer {
    fn valid(&self) -> bool {
        let url = |text: &String| url::Url::parse(text).is_ok();
        let fits = |list: &Option<Vec<String>>, count: usize, length: usize| {
            list.iter().flatten().count() <= count
                && list.iter().flatten().all(|item| utf16::len(item) <= length)
        };
        let route = match &self.route {
            SavedRoute::Link { url: text } => url(text),
            SavedRoute::Ssh { host, port } => !host.is_empty() && *port > 0,
        };
        computer_id(&self.id, "", "id").is_ok()
            && (1..=80).contains(&utf16::len(&self.name))
            && route
            && !self.device_id.is_empty()
            && self.addresses.iter().flatten().count() <= 16
            && self.addresses.iter().flatten().all(url)
            && self.macs.iter().flatten().count() <= 8
            && self.macs.iter().flatten().all(|mac| is_mac(mac))
            && fits(&self.features, 32, 32)
            && fits(&self.models, 5000, 256)
    }
}

/// A saved computer with its secret and the folders it listed.
pub(crate) struct Entry {
    pub(crate) saved: SavedComputer,
    pub(crate) secret: String,
    pub(crate) projects: Vec<ComputerProject>,
}

#[derive(Default)]
struct State {
    saved: Vec<SavedComputer>,
    secrets: Ordered,
    forget: HashMap<String, SecretGuard>,
    /// The folder list of each computer as it is on disk.
    kept: HashMap<String, String>,
    /// Computers written within the last minute, with the list still waiting.
    throttled: HashMap<String, (u64, Option<Vec<ComputerProject>>)>,
    turn: u64,
}

pub(crate) struct ComputerStore {
    directory: PathBuf,
    writing: fl_base::Serializer,
    state: Mutex<State>,
    log: Log,
}

fn line<T: Serialize>(value: &T) -> String {
    let mut text = serde_json::to_string(value).unwrap_or_default();
    text.push('\n');
    text
}

fn read<T: serde::de::DeserializeOwned + Default>(path: &Path) -> Result<T> {
    let Some(bytes) = fs::read_optional(path, MAX_FILE)? else {
        return Ok(T::default());
    };
    fl_base::json::from_slice(&bytes).map_err(|error| {
        Error::invalid(format!("cannot read {}", path.display())).with_source(error)
    })
}

impl ComputerStore {
    pub(crate) fn new(profile: &Path, log: Log) -> Result<Arc<Self>> {
        let directory = profile.join("computers");
        let saved: Vec<SavedComputer> = read(&directory.join("computers.json"))?;
        if !saved.iter().all(SavedComputer::valid) {
            return Err(Error::invalid("computers.json holds an invalid computer"));
        }
        let secrets: Ordered = read(&directory.join("secrets.json"))?;
        let forget = saved
            .iter()
            .filter_map(|entry| {
                Some((
                    entry.id.clone(),
                    register_secret(secrets.get(&entry.id)?.as_str()?),
                ))
            })
            .collect();
        Ok(Arc::new(Self {
            directory,
            writing: fl_base::Serializer::new(),
            state: Mutex::new(State {
                saved,
                secrets,
                forget,
                ..State::default()
            }),
            log,
        }))
    }

    pub(crate) fn entries(&self) -> Vec<Entry> {
        let mut state = lock(&self.state);
        let saved = state.saved.clone();
        saved
            .into_iter()
            .filter_map(|saved| {
                let secret = state.secrets.get(&saved.id)?.as_str()?.to_owned();
                let path = self.directory.join(format!("{}.json", saved.id));
                let projects: Vec<ComputerProject> = read(&path).unwrap_or_default();
                if let Ok(Some(text)) = fs::read_optional(&path, MAX_FILE) {
                    let text = String::from_utf8_lossy(&text).into_owned();
                    state.kept.insert(saved.id.clone(), text);
                }
                Some(Entry {
                    saved,
                    secret,
                    projects,
                })
            })
            .collect()
    }

    async fn write(&self, file: &str, text: String) -> Result<()> {
        let path = self.directory.join(file);
        fs::write_atomic(&path, text.into_bytes(), Some(0o600), &Abort::new()).await
    }

    /// Keeps a changed computer. With a secret it is new; without one it must be known. Saves
    /// happen in the order of the calls.
    pub(crate) fn save(
        self: &Arc<Self>,
        saved: SavedComputer,
        secret: Option<String>,
    ) -> BoxFuture<'static, Result<()>> {
        let waiting = turn(&self.writing);
        let store = Arc::clone(self);
        Box::pin(async move {
            let _turn = waiting.await?;
            store.write_saved(saved, secret).await
        })
    }

    async fn write_saved(&self, saved: SavedComputer, secret: Option<String>) -> Result<()> {
        let (mut list, secrets) = {
            let state = lock(&self.state);
            if secret.is_none() {
                let known = state.saved.iter().find(|known| known.id == saved.id);
                if known.is_none_or(|known| *known == saved) {
                    return Ok(());
                }
            }
            (state.saved.clone(), state.secrets.clone())
        };
        if let Some(secret) = &secret {
            let mut next = secrets;
            next.insert(saved.id.clone(), secret.as_str().into());
            self.write("secrets.json", line(&next)).await?;
            lock(&self.state).secrets = next;
        }
        match list.iter_mut().find(|known| known.id == saved.id) {
            Some(known) => *known = saved.clone(),
            None => list.push(saved.clone()),
        }
        self.write("computers.json", line(&list)).await?;
        let mut state = lock(&self.state);
        state.saved = list;
        if let Some(secret) = &secret {
            state.forget.insert(saved.id, register_secret(secret));
        }
        Ok(())
    }

    pub(crate) async fn remove(&self, id: &str) -> Result<()> {
        let _turn = turn(&self.writing).await;
        let (mut list, mut secrets) = {
            let state = lock(&self.state);
            (state.saved.clone(), state.secrets.clone())
        };
        list.retain(|saved| saved.id != id);
        self.write("computers.json", line(&list)).await?;
        lock(&self.state).saved = list;
        secrets.shift_remove(id);
        self.write("secrets.json", line(&secrets)).await?;
        {
            let mut state = lock(&self.state);
            state.secrets = secrets;
            state.forget.remove(id);
            state.kept.remove(id);
        }
        match tokio::fs::remove_file(self.directory.join(format!("{id}.json"))).await {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        }
    }

    /// Waits for the writes under way, so nothing lands after the daemon is gone.
    pub(crate) async fn stop(self: &Arc<Self>) {
        let waiting: Vec<String> = lock(&self.state).throttled.keys().cloned().collect();
        for id in waiting {
            self.flush_projects(&id);
        }
        // The writes queued above run before this turn comes.
        let _turn = turn(&self.writing).await;
        let mut state = lock(&self.state);
        state.throttled.clear();
        state.forget.clear();
    }
}
