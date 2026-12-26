//! The parts of one daemon, made one after the other, and the order they stop in.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};
use std::time::Duration;

use fl_base::{Error, Result, task};
use fl_computers::{Computers, Presence};
use fl_daemon_core::{Log, ProblemCode, RuntimeSpawner, Server, WorkspaceRegistry, refuse, wire};
use fl_daemon_remote::{LinkClient, RemoteControl};
use tokio::sync::watch;

use super::{Claim, RestartRequest};
use crate::flamewake::Flamewake;
use crate::lines::{LinesObserver, Observed};

pub(super) const COMMAND_TIMEOUT: Duration = Duration::from_secs(120);
/// Lets the answer to `POST /v1/shutdown` leave before connections close.
const SHUTDOWN_DELAY: Duration = Duration::from_millis(20);

pub(super) struct Services {
    pub lines: Arc<LinesObserver>,
    /// The folder of the home of Lines on this computer.
    pub home: Option<String>,
    pub log: Log,
    pub registry: OnceLock<Arc<WorkspaceRegistry>>,
    pub flamewake: OnceLock<Arc<Flamewake>>,
    pub presence: OnceLock<Arc<Presence>>,
    pub remote: OnceLock<Arc<RemoteControl>>,
    pub link: OnceLock<Arc<LinkClient>>,
    pub computers: OnceLock<Arc<Computers>>,
    pub server: Mutex<Option<Server>>,
    pub claim: Mutex<Option<Claim>>,
    /// Opening the home happens once, whoever asks first.
    pub waking: tokio::sync::OnceCell<()>,
    pub restarting: AtomicBool,
    pub shutdown_requested: AtomicBool,
    pub stopping: AtomicBool,
    pub over: watch::Sender<bool>,
}

impl Services {
    pub fn registry(&self) -> Arc<WorkspaceRegistry> {
        // Set before anything that asks for it exists.
        Arc::clone(self.registry.get().expect("the registry of the daemon"))
    }

    pub fn is_stopping(&self) -> bool {
        self.stopping.load(Ordering::SeqCst) || self.shutdown_requested.load(Ordering::SeqCst)
    }

    pub fn shutdown(self: &Arc<Self>) {
        self.shutdown_requested.store(true, Ordering::SeqCst);
        let this = Arc::clone(self);
        task::spawn(
            "daemon shutdown",
            Box::pin(async move {
                tokio::time::sleep(SHUTDOWN_DELAY).await;
                this.stop();
            }),
        );
    }

    pub async fn restart(self: Arc<Self>, on_restart: RestartRequest) -> Result<()> {
        let closing = || refuse(503, ProblemCode::ShuttingDown, "daemon is stopping");
        if self.is_stopping() {
            return Err(closing());
        }
        let workspaces = self.registry().prepare_restart().await?;
        if self.is_stopping() {
            return Err(closing());
        }
        on_restart(workspaces);
        self.restarting.store(true, Ordering::SeqCst);
        self.shutdown();
        Ok(())
    }

    /// Begins to stop; `over` tells when it is done.
    pub fn stop(self: &Arc<Self>) {
        if self.stopping.swap(true, Ordering::SeqCst) {
            return;
        }
        let this = Arc::clone(self);
        task::spawn("daemon stop", Box::pin(async move { this.halt().await }));
    }

    pub async fn halt(&self) {
        if let Some(flamewake) = self.flamewake.get() {
            flamewake.stop().await;
        }
        self.lines.stop();
        if let Some(link) = self.link.get() {
            link.stop();
        }
        if let Some(presence) = self.presence.get() {
            presence.stop();
        }
        if let Some(computers) = self.computers.get() {
            computers.halt();
        }
        let restarting = self.restarting.load(Ordering::SeqCst);
        let registry = self.registry.get();
        let close = async {
            if let Some(registry) = registry {
                registry.close_all(restarting).await;
            }
        };
        let remote = async {
            if let Some(remote) = self.remote.get() {
                remote.stop().await;
            }
        };
        tokio::join!(close, remote);
        if let Some(computers) = self.computers.get() {
            computers.stop().await;
        }
        let server = self
            .server
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(server) = server {
            server.stop().await;
        }
        let claim = self
            .claim
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        drop(claim);
        self.over.send_replace(true);
    }

    /// The spawner of a folder of the linked server.
    pub fn server_spawner(this: Weak<Self>) -> RuntimeSpawner {
        Arc::new(move |cwd, projectless, handlers| {
            let link = this.upgrade().and_then(|this| this.link.get().cloned());
            match link {
                Some(link) => (link.spawner())(cwd, projectless, handlers),
                None => Err(Error::invalid("This computer is not linked to a server.")),
            }
        })
    }

    pub fn announce_link(&self, state: &fl_proto_services::server::ServerLinkState) {
        self.registry().announce(&wire::link_changed(state));
    }

    /// Every message of a runtime, for all that follow them.
    pub fn observe(
        &self,
        workspace: &Arc<fl_daemon_core::Workspace>,
        message: &fl_base::json::JsonObject,
    ) {
        use fl_proto_services::server::ProjectLocation;
        // Events of another computer are observed there.
        if matches!(workspace.location(), Some(ProjectLocation::Computer(_))) {
            return;
        }
        if let Some(flamewake) = self.flamewake.get() {
            flamewake.pass.observe(workspace, message);
        }
        if workspace
            .location()
            .is_some_and(|at| *at != ProjectLocation::Local)
        {
            return;
        }
        if let Some(computers) = self.computers.get() {
            computers.observe(message);
        }
        if let Some(presence) = self.presence.get() {
            presence.observe(workspace, message);
        }
        if let Some(remote) = self.remote.get() {
            remote.observe(workspace, message);
        }
        let observed = Observed::Local(Arc::clone(workspace));
        self.lines.observe(&observed, message);
        if let Some(link) = self.link.get() {
            link.observe(workspace.cwd(), message);
        }
    }

    pub fn environment(
        env: &HashMap<std::ffi::OsString, std::ffi::OsString>,
        name: &str,
    ) -> Option<String> {
        let value = env.get(std::ffi::OsStr::new(name))?;
        Some(value.to_string_lossy().into_owned())
    }
}
