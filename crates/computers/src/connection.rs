//! The one link of this daemon to an added computer: presence, its folders and calls to it.

use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use fl_base::redact::redact;
use fl_base::time::now_ms;
use fl_base::{Abort, BoxFuture, Result};
use fl_proto_services::computers::{
    Computer, ComputerActivity, ComputerErrorCode, ComputerLinkKind, ComputerLoad, ComputerProject,
    ComputerProjects, ComputerStatus,
};
use reqwest::Response;
use tokio::sync::watch;
use tokio::time::Instant;

use crate::http;
use crate::link::Link;
use crate::pairing::{PEER_TIMEOUT, device_headers, peer_address, revoke_device};
use crate::routes::{Network, Way, describe_way, way_key, ways};
use crate::socket::{Event, PeerSocket, peer_socket};
use crate::ssh::SshEnv;
use crate::store::{ComputerStore, Entry, Log, SavedComputer, SavedRoute};
use crate::util::{command_refused, lock, offline};
use crate::wake::wake_up;

mod calls;

mod view;
pub(crate) use calls::Call;

const WAKING: Duration = Duration::from_secs(90);

#[derive(Clone)]
pub(crate) struct ConnectionOptions {
    /// Epoch of this daemon: a peer with the same one is this computer.
    pub(crate) epoch: String,
    pub(crate) env: SshEnv,
    pub(crate) store: Arc<ComputerStore>,
    pub(crate) network: Network,
    pub(crate) changed: Arc<dyn Fn() + Send + Sync>,
    pub(crate) log: Log,
}

pub(crate) struct State {
    pub(crate) status: ComputerStatus,
    pub(crate) error: Option<ComputerErrorCode>,
    pub(crate) latency_ms: Option<u64>,
    pub(crate) load: Option<ComputerLoad>,
    /// Grows when the folders change. It starts at the clock, so a restarted daemon never repeats
    /// a number a window still holds.
    pub(crate) revision: u64,
    /// The same for what runs there.
    pub(crate) activity_revision: u64,
    /// Grows when the computer is reached another way, so sockets to it are opened anew at once.
    pub(crate) generation: u64,
    pub(crate) activity: Vec<ComputerActivity>,
    pub(crate) peer_epoch: String,
    pub(crate) saved: SavedComputer,
    pub(crate) projects: Vec<ComputerProject>,
    pub(crate) link: Option<Arc<Link>>,
    pub(crate) wake: Option<Abort>,
    pub(crate) waking_until: Option<Instant>,
    running: Option<watch::Receiver<bool>>,
}

/// An added computer.
pub struct Connection {
    pub(crate) id: String,
    pub(crate) secret: String,
    pub(crate) options: ConnectionOptions,
    pub(crate) stop: Abort,
    state: Mutex<State>,
    /// Counts the changes of the status, for whoever waits for it.
    changes: watch::Sender<u64>,
    /// Counts the times the way to the computer went away.
    pub(crate) down: watch::Sender<u64>,
    this: Weak<Connection>,
}

impl Connection {
    pub(crate) fn new(entry: Entry, options: ConnectionOptions) -> Arc<Self> {
        let Entry {
            saved,
            secret,
            projects,
        } = entry;
        let started = u64::try_from(now_ms()).unwrap_or(0);
        Arc::new_cyclic(|this| Self {
            id: saved.id.clone(),
            secret,
            options,
            stop: Abort::new(),
            state: Mutex::new(State {
                status: ComputerStatus::Connecting,
                error: None,
                latency_ms: None,
                load: None,
                revision: started,
                activity_revision: started,
                generation: 0,
                activity: Vec::new(),
                peer_epoch: String::new(),
                saved,
                projects,
                link: None,
                wake: None,
                waking_until: None,
                running: None,
            }),
            changes: watch::Sender::new(0),
            down: watch::Sender::new(0),
            this: this.clone(),
        })
    }

    pub(crate) fn state(&self) -> std::sync::MutexGuard<'_, State> {
        lock(&self.state)
    }

    pub(crate) fn this(&self) -> Option<Arc<Self>> {
        self.this.upgrade()
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn name(&self) -> String {
        self.state().saved.name.clone()
    }

    pub fn status(&self) -> ComputerStatus {
        self.state().status
    }

    /// The folders it listed last.
    pub fn projects(&self) -> Vec<ComputerProject> {
        self.state().projects.clone()
    }

    /// The epoch of its daemon; a new one knows nothing of before.
    pub fn peer_epoch(&self) -> String {
        self.state().peer_epoch.clone()
    }

    /// What runs there, with the number that grows when it changes.
    pub fn activity(&self) -> (u64, Vec<ComputerActivity>) {
        let state = self.state();
        (state.activity_revision, state.activity.clone())
    }

    pub(crate) fn start(&self) {
        let Some(this) = self.this() else { return };
        let mut state = self.state();
        if state.running.is_some() || self.stop.is_aborted() {
            return;
        }
        let (over, running) = watch::channel(false);
        state.running = Some(running);
        fl_base::task::spawn(
            "computer",
            Box::pin(async move {
                Arc::clone(&this).run().await;
                this.state().running = None;
                over.send_replace(true);
            }),
        );
    }

    pub(crate) fn retry(&self) {
        let waiting = {
            let state = self.state();
            state.running.is_some().then(|| state.wake.clone())
        };
        match waiting {
            Some(Some(wake)) => wake.cancel(),
            Some(None) => {}
            None => self.start(),
        }
    }

    pub(crate) fn stop(&self) -> BoxFuture<'static, ()> {
        self.stop.cancel();
        let running = self.state().running.clone();
        Box::pin(async move {
            if let Some(mut running) = running {
                let _ = running.wait_for(|over| *over).await;
            }
        })
    }

    pub(crate) fn wakeable(saved: &SavedComputer) -> bool {
        saved.macs.as_ref().is_some_and(|macs| !macs.is_empty())
            && saved.last.as_ref().is_some_and(|last| {
                last.kind == fl_proto_services::computers::ComputerRouteKind::Lan
            })
    }

    /// Sends the wake packet, then tries to connect every few seconds for a while.
    pub(crate) async fn wake(&self) -> Result<()> {
        let macs = {
            let state = self.state();
            if state.status == ComputerStatus::Online || !Self::wakeable(&state.saved) {
                return Err(command_refused("This computer cannot be woken from here."));
            }
            state.saved.macs.clone().unwrap_or_default()
        };
        wake_up(&macs, self.options.network.send.as_ref()).await?;
        self.state().waking_until = Some(Instant::now() + WAKING);
        self.retry();
        Ok(())
    }

    /// Changes what is kept about the computer; the write follows in the order of the calls.
    pub(crate) fn update(&self, patch: impl FnOnce(&mut SavedComputer)) -> BoxFuture<'static, ()> {
        let save = {
            let mut state = self.state();
            patch(&mut state.saved);
            self.options.store.save(state.saved.clone(), None)
        };
        let log = Arc::clone(&self.options.log);
        let written = fl_base::task::spawn(
            "computer save",
            Box::pin(async move {
                if let Err(error) = save.await {
                    log(&format!("computers: {}", redact(&error.to_string())));
                }
            }),
        );
        Box::pin(async move {
            let _ = written.await;
        })
    }

    pub(crate) fn set(&self, status: ComputerStatus, error: Option<ComputerErrorCode>) {
        {
            let mut state = self.state();
            state.status = status;
            state.error = error;
        }
        self.changes.send_modify(|count| *count += 1);
        (self.options.changed)();
    }

    pub(crate) fn when_online(&self, signal: &Abort) -> BoxFuture<'static, Result<()>> {
        let mut changes = self.changes.subscribe();
        let this = self.this.clone();
        let signal = signal.clone();
        Box::pin(async move {
            loop {
                let online = this
                    .upgrade()
                    .is_some_and(|connection| connection.status() == ComputerStatus::Online);
                if online {
                    return Ok(());
                }
                tokio::select! {
                    reason = signal.cancelled() => return Err(reason),
                    changed = changes.changed() => {
                        // A removed computer never comes back; only the signal ends the wait.
                        if changed.is_err() {
                            return Err(signal.cancelled().await);
                        }
                    }
                }
            }
        })
    }

    pub(crate) fn ways(&self) -> Vec<Way> {
        ways(&self.state().saved, &self.options.network)
    }
}
