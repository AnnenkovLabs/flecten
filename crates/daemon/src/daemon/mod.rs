//! The headless core of a profile: takes the single-instance lock, listens on loopback and
//! publishes where it listens in a private discovery record.

mod gateway;
mod home;
mod parts;
mod remote;
mod services;
mod start;

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use fl_base::fs::ProcessLock;
use fl_base::paths::{DaemonRecord, daemon_record_path, read_daemon_record};
use fl_base::redact::SecretGuard;
use fl_daemon_core::{Log, OpenWorkspace, Retention};
use tokio::sync::watch;

pub use start::start_daemon;

/// Told the folders that were open when a client asked the daemon to make place for a new one.
pub type RestartRequest = Arc<dyn Fn(Vec<OpenWorkspace>) + Send + Sync>;

pub struct DaemonOptions {
    /// Directory of the settings profile the daemon serves; one daemon per profile.
    pub profile: PathBuf,
    /// Loopback port; 0 picks a free one.
    pub port: u16,
    /// Lives only as long as the process that started it.
    pub owned: bool,
    pub service: bool,
    /// Run as a Flecten server: remote listener always on, computers link in, retention `always`.
    pub server: bool,
    pub retain: Option<Retention>,
    /// Only a host with a launcher can replace itself.
    pub on_restart: Option<RestartRequest>,
    pub env: HashMap<OsString, OsString>,
    pub log: Log,
}

impl DaemonOptions {
    /// A daemon of `profile` with the environment of this process that logs nowhere.
    pub fn new(profile: PathBuf) -> Self {
        Self {
            profile,
            port: 0,
            owned: false,
            service: false,
            server: false,
            retain: None,
            on_restart: None,
            env: std::env::vars_os().collect(),
            log: Arc::new(|_| {}),
        }
    }

    pub(crate) fn text(&self, name: &str) -> Option<String> {
        let value = self.env.get(std::ffi::OsStr::new(name))?;
        let value = value.to_string_lossy().into_owned();
        (!value.is_empty()).then_some(value)
    }
}

/// Profiles this process serves: the pid lock cannot tell two daemons of one process apart.
static SERVING: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(Mutex::default);

fn serving() -> std::sync::MutexGuard<'static, HashSet<PathBuf>> {
    SERVING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What makes this process the daemon of its profile.
struct Claim {
    profile: PathBuf,
    token: String,
    lock: ProcessLock,
    _secret: SecretGuard,
}

impl Drop for Claim {
    fn drop(&mut self) {
        // The record may already belong to a newer daemon.
        if read_daemon_record(&self.profile).is_some_and(|record| record.token == self.token) {
            let _ = std::fs::remove_file(daemon_record_path(&self.profile));
        }
        self.lock.release();
        serving().remove(&self.profile);
    }
}

/// A running daemon.
pub struct Daemon {
    pub record: DaemonRecord,
    services: Arc<services::Services>,
    stopped: watch::Receiver<bool>,
}

impl Daemon {
    /// Opens a folder, as a client would.
    pub fn open(&self, folder: &OpenWorkspace) -> fl_base::Result<()> {
        let folder = serde_json::to_value(folder)?;
        self.services.registry().open(folder).map(drop)
    }

    /// Stops runtimes, closes connections and removes the discovery record. Idempotent.
    pub async fn stop(&self) {
        self.services.stop();
        self.stopped().await;
    }

    /// Resolves once the daemon has stopped, whoever asked for it.
    pub async fn stopped(&self) {
        let mut stopped = self.stopped.clone();
        let _ = stopped.wait_for(|over| *over).await;
    }
}
