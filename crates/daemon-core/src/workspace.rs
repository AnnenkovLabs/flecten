use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use fl_base::BoxFuture;
use fl_base::json::JsonObject;
use fl_ports::CommandInput;
use fl_proto_services::server::ProjectLocation;
use tokio::runtime::Handle;

use crate::event_ring::RingLimits;
use crate::runtime_process::RuntimeSpawner;
use crate::schema::{Retention, WorkspaceInfo, WorkspaceState};
use crate::wire;

mod requests;
mod state;
mod stopping;
mod stream;
mod supervision;

use state::State;
pub use stream::{Attachment, Resumption, Stream, WorkspaceSink};

/// How long a dropped connection may come back before a `clients` runtime stops.
pub const RESUME_GRACE: Duration = Duration::from_secs(10);

/// Answers the commands that belong to the daemon and not to a runtime: the command, its id (empty
/// when it has none), the stream it came on and the workspace. Nothing sends it to the runtime.
pub type DaemonCommands = Arc<
    dyn Fn(
            &CommandInput,
            &str,
            Option<&Arc<Stream>>,
            &Arc<Workspace>,
        ) -> Option<BoxFuture<'static, JsonObject>>
        + Send
        + Sync,
>;

/// Sees every message of a runtime before the clients do.
pub type Observe = Arc<dyn Fn(&Arc<Workspace>, &JsonObject) + Send + Sync>;

/// Receives one line for the log of the daemon.
pub type Log = Arc<dyn Fn(&str) + Send + Sync>;

/// What a workspace is made of.
pub struct WorkspaceOptions {
    pub id: String,
    pub cwd: String,
    pub projectless: bool,
    pub epoch: String,
    pub retain: Retention,
    /// The home of Lines.
    pub lines: bool,
    /// Nothing for a folder of this computer.
    pub location: Option<ProjectLocation>,
    pub spawn: RuntimeSpawner,
    pub daemon: Option<DaemonCommands>,
    pub observe: Option<Observe>,
    /// The one sequence of cursors of the daemon.
    pub cursors: Arc<AtomicU64>,
    pub ring: RingLimits,
    /// See `RESUME_GRACE`.
    pub grace: Duration,
    pub log: Log,
}

/// One workspace of the daemon: supervises its runtime, routes every reply to the client that asked,
/// fans events out to all attached streams, and keeps the recent messages for a connection that comes
/// back. It holds no harness logic: it moves JSON lines.
///
/// The runtime, the observer and the daemon are only called without the lock, because they call
/// back; a stream is called under it, so all streams see the messages in one order.
pub struct Workspace {
    options: WorkspaceOptions,
    state: Mutex<State>,
    /// Timers and tasks run here, whichever thread asks for them.
    runtime: Handle,
    this: Weak<Workspace>,
}

impl Workspace {
    /// A workspace without a runtime; `open` starts it. Needs a tokio runtime.
    pub fn new(options: WorkspaceOptions) -> Arc<Self> {
        let runtime = Handle::current();
        let state = State::new(Arc::clone(&options.cursors), options.ring, runtime.clone());
        Arc::new_cyclic(|this| Self {
            options,
            state: Mutex::new(state),
            runtime,
            this: this.clone(),
        })
    }

    /// The stable address of the folder.
    pub fn id(&self) -> &str {
        &self.options.id
    }

    /// The folder, as its own computer writes it.
    pub fn cwd(&self) -> &str {
        &self.options.cwd
    }

    pub fn projectless(&self) -> bool {
        self.options.projectless
    }

    /// Whether it is the home of Lines.
    pub fn is_lines_home(&self) -> bool {
        self.options.lines
    }

    /// Where the folder is; nothing for this computer.
    pub fn location(&self) -> Option<&ProjectLocation> {
        self.options.location.as_ref()
    }

    /// What a client sees of the workspace.
    pub fn info(&self) -> WorkspaceInfo {
        let state = self.lock();
        let doing = match &state.runtime {
            _ if state.locked.is_some() => WorkspaceState::Locked,
            None => WorkspaceState::Stopped,
            Some(_) if state.ready => WorkspaceState::Running,
            Some(_) => WorkspaceState::Starting,
        };
        WorkspaceInfo {
            id: self.options.id.clone(),
            cwd: self.options.cwd.clone(),
            projectless: self.options.projectless,
            lines: self.options.lines,
            location: self.options.location.clone(),
            state: doing,
            clients: state.streams.len(),
            cursor: state.ring.head(),
            boot_cursor: state.boot_cursor,
            pid: state
                .runtime
                .as_ref()
                .and_then(|slot| Some(slot.process.as_ref()?.pid())),
        }
    }

    /// Starts the runtime now. A `clients` workspace nobody attaches to stops after the grace.
    pub fn open(&self) {
        let mut state = self.lock();
        if state.closed {
            return;
        }
        state.locked = None;
        if state.stopping.is_some() {
            state.restart = true;
        }
        if state.leases == 0 {
            self.arm_idle_stop(&mut state);
        }
        self.start(state);
    }

    /// A message for one client only, such as the refusal of its own command.
    pub fn reply(&self, client_id: &str, message: JsonObject) {
        self.lock().append(&wire::line(message), Some(client_id));
    }

    /// A daemon message for every stream of the workspace.
    pub fn announce(&self, message: JsonObject) {
        self.lock().append(&wire::line(message), None);
    }

    /// A line for the streams that are open now; nobody gets it later. Of a `level` only the newest
    /// matters, so a slow stream may skip the older ones.
    pub fn live(&self, line: &str, level: bool) {
        for stream in &self.lock().streams {
            stream.sink().live(line, level);
        }
    }

    /// Ends every stream and stops the runtime for good. Begins at the call.
    pub fn close(&self, restarting: bool) -> BoxFuture<'static, ()> {
        let streams = {
            let mut state = self.lock();
            state.closed = true;
            state.idle = None;
            state.restarts.cancel();
            state.streams.clone()
        };
        for stream in streams {
            stream.sink().close(restarting);
        }
        self.stop(self.lock())
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn observe(&self, message: &JsonObject) {
        if let (Some(observe), Some(this)) = (&self.options.observe, self.this.upgrade()) {
            observe(&this, message);
        }
    }

    fn log(&self, text: &str) {
        (self.options.log)(&format!("[{}] {text}", self.options.id));
    }

    /// A folder of an added computer: its own daemon supervises the runtime.
    fn is_elsewhere(&self) -> bool {
        matches!(self.options.location, Some(ProjectLocation::Computer(_)))
    }
}
