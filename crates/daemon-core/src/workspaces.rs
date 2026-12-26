use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use fl_base::json::JsonObject;
use fl_base::{BoxFuture, Result};
use fl_proto_services::server::ProjectLocation;
use futures_util::future::join_all;
use indexmap::IndexMap;
use serde_json::Value;

use crate::event_ring::RingLimits;
use crate::folder::{checked_folder, invalid};
use crate::problem::{ProblemCode, refuse};
use crate::runtime_process::RuntimeSpawner;
use crate::schema::{OpenWorkspace, Retention, WorkspaceInfo};
use crate::wire;
use crate::workspace::{DaemonCommands, Log, Observe, Workspace, WorkspaceOptions};

mod restart;

/// Folders of the linked Flecten server: their runtime is the link, not a child process.
pub struct ServerRuntimes {
    pub spawn: RuntimeSpawner,
    /// The home of Lines on the server, once it is known.
    pub home: Arc<dyn Fn() -> Option<String> + Send + Sync>,
}

/// Gives the spawner of an added computer by its id, or says why it cannot be used.
pub type ComputerRuntimes = Arc<dyn Fn(&str) -> Result<RuntimeSpawner> + Send + Sync>;

/// What the workspaces of one daemon have in common.
pub struct RegistryOptions {
    /// The folder of the home of Lines on this computer.
    pub home: Option<String>,
    pub server: Option<ServerRuntimes>,
    pub computers: Option<ComputerRuntimes>,
    pub epoch: String,
    pub retain: Retention,
    pub spawn: RuntimeSpawner,
    pub daemon: Option<DaemonCommands>,
    pub observe: Option<Observe>,
    pub log: Log,
    /// See `RESUME_GRACE`.
    pub grace: Duration,
    pub ring: RingLimits,
}

/// The workspaces of one daemon and the single cursor sequence their messages share.
pub struct WorkspaceRegistry {
    options: RegistryOptions,
    cursors: Arc<AtomicU64>,
    open: Mutex<Open>,
}

#[derive(Default)]
struct Open {
    workspaces: IndexMap<String, Arc<Workspace>>,
    /// A restart is being prepared: nothing opens or closes.
    draining: bool,
}

impl WorkspaceRegistry {
    pub fn new(options: RegistryOptions) -> Self {
        Self {
            options,
            cursors: Arc::default(),
            open: Mutex::default(),
        }
    }

    /// Opens a folder, or returns the workspace that already serves it. `input` is an
    /// `OpenWorkspace` that is not checked yet.
    pub fn open(&self, input: Value) -> Result<Arc<Workspace>> {
        self.accepts()?;
        let input = OpenWorkspace::parse(input)
            .map_err(|_| invalid("expected { cwd: string, projectless?: boolean }"))?;
        let projectless = input.projectless.unwrap_or(false);
        let location = input
            .location
            .filter(|location| *location != ProjectLocation::Local);
        let spawn = self.spawner(location.as_ref())?;
        let (cwd, id) = checked_folder(input.cwd, location.as_ref())?;
        let workspace = {
            let mut open = self.lock();
            match open.workspaces.get(&id) {
                Some(existing) if existing.projectless() != projectless => {
                    let message = "the folder is already open in the other project mode";
                    return Err(refuse(409, ProblemCode::WorkspaceConflict, message));
                }
                Some(existing) => Arc::clone(existing),
                None => {
                    let created = self.create(id.clone(), cwd, projectless, location, spawn);
                    open.workspaces.insert(id, Arc::clone(&created));
                    created
                }
            }
        };
        workspace.open();
        Ok(workspace)
    }

    fn create(
        &self,
        id: String,
        cwd: String,
        projectless: bool,
        location: Option<ProjectLocation>,
        spawn: RuntimeSpawner,
    ) -> Arc<Workspace> {
        let home = match &location {
            None => self.options.home.clone(),
            Some(ProjectLocation::Server) => self
                .options
                .server
                .as_ref()
                .and_then(|server| (server.home)()),
            Some(_) => None,
        };
        let lines = home.is_some_and(|home| home == cwd);
        let retain = match &location {
            Some(ProjectLocation::Computer(_)) => Retention::Clients,
            Some(_) => Retention::Always,
            None if lines => Retention::Always,
            None => self.options.retain,
        };
        Workspace::new(WorkspaceOptions {
            id,
            cwd,
            projectless,
            epoch: self.options.epoch.clone(),
            retain,
            lines,
            location,
            spawn,
            daemon: self.options.daemon.clone(),
            observe: self.options.observe.clone(),
            cursors: Arc::clone(&self.cursors),
            ring: self.options.ring,
            grace: self.options.grace,
            log: Arc::clone(&self.options.log),
        })
    }

    fn spawner(&self, location: Option<&ProjectLocation>) -> Result<RuntimeSpawner> {
        let refused = |message: String| refuse(409, ProblemCode::CommandRefused, message);
        match location {
            None | Some(ProjectLocation::Local) => Ok(Arc::clone(&self.options.spawn)),
            Some(ProjectLocation::Server) => match &self.options.server {
                Some(server) => Ok(Arc::clone(&server.spawn)),
                None => Err(refused(
                    "This computer is not linked to a server.".to_owned(),
                )),
            },
            Some(ProjectLocation::Computer(id)) => match &self.options.computers {
                Some(computers) => computers(id).map_err(|error| refused(error.message)),
                None => Err(refused("Computers are unavailable.".to_owned())),
            },
        }
    }

    /// An open workspace by its id.
    pub fn get(&self, id: &str) -> Option<Arc<Workspace>> {
        self.lock().workspaces.get(id).cloned()
    }

    /// Every open workspace, in the order they were opened.
    pub fn list(&self) -> Vec<WorkspaceInfo> {
        self.all()
            .iter()
            .map(|workspace| workspace.info())
            .collect()
    }

    /// Ends a workspace; false when the id is unknown. `force` is for the daemon itself: the person
    /// can never remove the home of Lines.
    pub fn close(&self, id: &str, force: bool) -> BoxFuture<'static, Result<bool>> {
        let closed = self
            .take(id, force)
            .map(|workspace| workspace.map(|open| open.close(false)));
        Box::pin(async move {
            match closed? {
                Some(closed) => closed.await,
                None => return Ok(false),
            }
            Ok(true)
        })
    }

    fn take(&self, id: &str, force: bool) -> Result<Option<Arc<Workspace>>> {
        self.accepts()?;
        let mut open = self.lock();
        let Some(workspace) = open.workspaces.get(id) else {
            return Ok(None);
        };
        if workspace.is_lines_home() && !force {
            let message = "The Lines home cannot be removed.";
            return Err(refuse(409, ProblemCode::CommandRefused, message));
        }
        Ok(open.workspaces.shift_remove(id))
    }

    /// A daemon message for every stream of every workspace.
    pub fn announce(&self, message: &JsonObject) {
        for workspace in self.all() {
            workspace.announce(message.clone());
        }
    }

    /// See `Workspace::live`.
    pub fn live(&self, message: JsonObject, level: bool) {
        let line = wire::line(message);
        for workspace in self.all() {
            workspace.live(&line, level);
        }
    }

    /// Every folder served through the link, for when the link comes back or is removed.
    pub fn remote(&self) -> Vec<Arc<Workspace>> {
        let mut all = self.all();
        all.retain(|workspace| workspace.location() == Some(&ProjectLocation::Server));
        all
    }

    /// Ends every workspace. Begins at the call.
    pub fn close_all(&self, restarting: bool) -> BoxFuture<'static, ()> {
        let all = std::mem::take(&mut self.lock().workspaces);
        let closed: Vec<_> = all
            .values()
            .map(|workspace| workspace.close(restarting))
            .collect();
        Box::pin(async move {
            join_all(closed).await;
        })
    }

    fn accepts(&self) -> Result<()> {
        match self.lock().draining {
            true => Err(refuse(
                503,
                ProblemCode::ShuttingDown,
                "the daemon is restarting",
            )),
            false => Ok(()),
        }
    }

    fn all(&self) -> Vec<Arc<Workspace>> {
        self.lock().workspaces.values().cloned().collect()
    }

    fn lock(&self) -> MutexGuard<'_, Open> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
