//! What the tools reach: every app command, the open window and the ports of higher subsystems.

mod bus;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_ports::{Awake, LinesHome, ModuleFolders, Monitors, OnDrop, Peers, Shell};

use crate::confirm::Confirmations;
use crate::storage::Cleanup;
use fl_events::storage::SessionSummary;

/// What the app gives when it builds the host.
pub struct AgentPorts {
    pub shell: Arc<dyn Shell>,
    pub modules: Arc<dyn ModuleFolders>,
    pub lines: Arc<dyn LinesHome>,
    pub awake: Arc<dyn Awake>,
}

/// One per app: tools are built anew for every registry, so what has to outlive that lives here.
pub struct AgentHost {
    pub(crate) ports: AgentPorts,
    bus: bus::Bus,
    monitors: Mutex<Option<Arc<dyn Monitors>>>,
    peers: Mutex<Option<Arc<dyn Peers>>>,
    pub(crate) deletions: Confirmations<Vec<SessionSummary>>,
    /// The calling chat and the sentence about the prices it was shown.
    pub(crate) switches: Confirmations<(String, String)>,
    pub(crate) cleanups: Confirmations<Cleanup>,
    pub(crate) awake_hold: Mutex<Option<OnDrop>>,
    /// One writer at a time: two section edits of one reply must not overwrite each other.
    pub(crate) plan_writes: tokio::sync::Mutex<()>,
}

pub(crate) fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl AgentHost {
    pub fn new(ports: AgentPorts) -> Arc<Self> {
        Arc::new(Self {
            ports,
            bus: bus::Bus::default(),
            monitors: Mutex::new(None),
            peers: Mutex::new(None),
            deletions: Confirmations::new(),
            switches: Confirmations::new(),
            cleanups: Confirmations::new(),
            awake_hold: Mutex::new(None),
            plan_writes: tokio::sync::Mutex::new(()),
        })
    }

    /// Feeds watched commands to their chats; set with the schedule service.
    pub fn set_monitors(&self, monitors: Arc<dyn Monitors>) {
        *locked(&self.monitors) = Some(monitors);
    }

    /// Messaging between chats that work side by side; set where a person can open them.
    pub fn set_peers(&self, peers: Arc<dyn Peers>) {
        *locked(&self.peers) = Some(peers);
    }

    pub(crate) fn monitors(&self) -> Option<Arc<dyn Monitors>> {
        locked(&self.monitors).clone()
    }

    pub(crate) fn peers(&self) -> Option<Arc<dyn Peers>> {
        locked(&self.peers).clone()
    }
}
