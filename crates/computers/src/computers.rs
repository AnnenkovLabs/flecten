//! The added computers of this daemon: their connections and what changes about them.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use axum::extract::Request;
use axum::response::Response;
use fl_base::json::JsonObject;
use fl_base::redact::redact;
use fl_base::{Abort, BoxFuture, Result};
use fl_daemon_core::{
    ComputerRoutes, RuntimeHandlers, RuntimeProcess, RuntimeSpawner, Workspace, WorkspaceRegistry,
    not_found, wire, workspace_id,
};
use fl_proto_services::computers::{ComputerLoad, ComputerSelf, ComputerStatus, ComputersState};
use fl_proto_services::server::ProjectLocation;
use serde_json::Value;

use crate::connection::{Connection, ConnectionOptions};
use crate::forwards::Forwards;
use crate::led::Led;
use crate::load::{LoadWatch, watch_load};
use crate::moves::Moves;
use crate::pairing::PEER_TIMEOUT;
use crate::proxy::{ProxiedFolder, proxy_peer};
use crate::routes::Network;
use crate::runtime::{ComputerRuntime, computer_runtime};
use crate::ssh::SshEnv;
use crate::store::{ComputerStore, Entry, Log, SavedComputer};
use crate::util::{command_refused, computer_name, lock};

mod announce;

mod folders_there;

const ANNOUNCE: Duration = Duration::from_millis(50);

/// What the added computers need from the daemon around them.
pub struct ComputersOptions {
    pub profile: PathBuf,
    pub version: String,
    pub epoch: String,
    /// What `ssh` runs with.
    pub env: SshEnv,
    pub registry: Arc<dyn Fn() -> Result<Arc<WorkspaceRegistry>> + Send + Sync>,
    pub announce: Arc<dyn Fn(JsonObject) + Send + Sync>,
    /// Told at once about every change of a connection, unlike the throttled announcement.
    pub observe: Option<Arc<dyn Fn() + Send + Sync>>,
    /// This computer's own `projects.list`, see `local_projects`.
    pub projects: Arc<dyn Fn() -> BoxFuture<'static, Result<Vec<JsonObject>>> + Send + Sync>,
    /// Agents at work on this computer.
    pub running: Arc<dyn Fn() -> u64 + Send + Sync>,
    /// A move changed the folders or chats of this computer.
    pub refresh: Arc<dyn Fn() + Send + Sync>,
    pub network: Network,
    pub log: Arc<dyn Fn(&str) + Send + Sync>,
}

/// What the connections, moves and led chats of one daemon share.
pub(crate) struct Hub {
    pub(crate) options: ComputersOptions,
    connections: Mutex<Vec<Arc<Connection>>>,
    /// Load of this computer, read only while some other one is online.
    load: Mutex<Option<ComputerLoad>>,
}

impl Hub {
    pub(crate) fn connection(&self, id: &str) -> Option<Arc<Connection>> {
        lock(&self.connections)
            .iter()
            .find(|connection| connection.id == id)
            .cloned()
    }

    pub(crate) fn connections(&self) -> Vec<Arc<Connection>> {
        lock(&self.connections).clone()
    }

    pub(crate) fn load(&self) -> Option<ComputerLoad> {
        lock(&self.load).clone()
    }

    pub(crate) fn log(&self, line: &str) {
        (self.options.log)(line);
    }

    pub(crate) fn state(&self) -> ComputersState {
        ComputersState {
            this: ComputerSelf {
                name: computer_name(),
                version: self.options.version.clone(),
                load: self.load(),
            },
            computers: self
                .connections()
                .iter()
                .map(|connection| connection.computer())
                .collect(),
        }
    }
}

#[derive(Default)]
struct Announced {
    scheduled: bool,
    last: String,
}

/// The added computers and the `computers.*` commands.
pub struct Computers {
    pub(crate) hub: Arc<Hub>,
    pub(crate) store: Arc<ComputerStore>,
    pub(crate) moves: Arc<Moves>,
    pub(crate) led: Arc<Led>,
    pub(crate) forwards: Forwards,
    pub(crate) runtimes: Mutex<Vec<(String, Arc<ComputerRuntime>)>>,
    /// SSH hosts being added right now.
    pub(crate) adding: Mutex<Vec<String>>,
    pub(crate) stop: Abort,
    announced: Mutex<Announced>,
    watching: Mutex<Option<LoadWatch>>,
    stopping: AtomicBool,
    pub(crate) this: Weak<Computers>,
}

impl Computers {
    /// Reads the saved computers. Needs a tokio runtime.
    pub fn new(options: ComputersOptions) -> Result<Arc<Self>> {
        let log: Log = Arc::clone(&options.log);
        let store = ComputerStore::new(&options.profile, log)?;
        let hub = Arc::new(Hub {
            options,
            connections: Mutex::default(),
            load: Mutex::default(),
        });
        let computers = Arc::new_cyclic(|this| Self {
            moves: Moves::new(Arc::clone(&hub)),
            led: Led::new(Arc::clone(&hub)),
            hub,
            store,
            forwards: Forwards::default(),
            runtimes: Mutex::default(),
            adding: Mutex::default(),
            stop: Abort::new(),
            announced: Mutex::default(),
            watching: Mutex::default(),
            stopping: AtomicBool::new(false),
            this: this.clone(),
        });
        for entry in computers.store.entries() {
            let connection = computers.connect(entry);
            lock(&computers.hub.connections).push(connection);
        }
        Ok(computers)
    }

    pub(crate) fn connect(&self, entry: Entry) -> Arc<Connection> {
        let this = self.this.clone();
        Connection::new(
            entry,
            ConnectionOptions {
                epoch: self.hub.options.epoch.clone(),
                env: self.hub.options.env.clone(),
                store: Arc::clone(&self.store),
                network: self.hub.options.network.clone(),
                changed: Arc::new(move || {
                    if let Some(computers) = this.upgrade() {
                        computers.changed();
                    }
                }),
                log: Arc::clone(&self.hub.options.log),
            },
        )
    }

    pub fn start(&self) {
        for connection in self.hub.connections() {
            connection.start();
        }
        self.moves.start();
        self.led.changed();
    }

    /// Before the runtimes close: what is under way stops here and goes on in the next daemon.
    pub fn halt(&self) {
        self.moves.halt();
    }

    pub fn stop(&self) -> BoxFuture<'static, ()> {
        self.stopping.store(true, Ordering::SeqCst);
        self.stop.cancel();
        lock(&self.watching).take();
        let connections = self.hub.connections();
        let moves = Arc::clone(&self.moves);
        let led = Arc::clone(&self.led);
        let this = self.this.upgrade();
        let store = Arc::clone(&self.store);
        Box::pin(async move {
            let ended = futures_util::future::join_all(connections.iter().map(|c| c.stop()));
            let forwards = async {
                if let Some(computers) = &this {
                    computers.forwards.stop().await;
                }
            };
            tokio::join!(moves.stop(), led.stop(), forwards, ended);
            store.stop().await;
        })
    }

    /// The added computers as they are now: what they list and what runs there.
    pub fn connections(&self) -> Vec<Arc<Connection>> {
        self.hub.connections()
    }

    pub(crate) fn connection(&self, id: &str) -> Result<Arc<Connection>> {
        self.hub
            .connection(id)
            .ok_or_else(|| command_refused("This computer is not in the list."))
    }

    /// Events of the folders of this computer: a run that ended may free a leader.
    pub fn observe(&self, message: &JsonObject) {
        self.led.observe(message);
    }

    /// Saves a newly paired computer and waits a while for it to come online.
    pub(crate) async fn add(
        &self,
        saved: SavedComputer,
        secret: String,
    ) -> Result<Arc<Connection>> {
        self.store.save(saved.clone(), Some(secret.clone())).await?;
        // A daemon that began to stop must not be left with a connection nobody ends.
        self.stop.check()?;
        let connection = self.connect(Entry {
            saved,
            secret,
            projects: Vec::new(),
        });
        lock(&self.hub.connections).push(Arc::clone(&connection));
        connection.start();
        self.changed();
        let patience = self.stop.with_timeout(PEER_TIMEOUT);
        let _ = connection.when_online(&patience).await;
        Ok(connection)
    }

    pub(crate) async fn remove(&self, id: &str) -> Result<()> {
        let connection = self.connection(id)?;
        let registry = (self.hub.options.registry)()?;
        let location = ProjectLocation::Computer(id.to_owned());
        for workspace in registry.list() {
            if workspace.location.as_ref() == Some(&location) {
                registry.close(&workspace.id, true).await?;
                lock(&self.runtimes).retain(|(known, _)| *known != workspace.id);
            }
        }
        self.store.remove(id).await?;
        lock(&self.hub.connections).retain(|known| known.id != id);
        self.moves.removed(id);
        self.forwards.close(id, None).await;
        self.changed();
        connection.unpair().await;
        connection.stop().await;
        Ok(())
    }
}
