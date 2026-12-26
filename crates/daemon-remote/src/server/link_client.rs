//! The computer's side of the link: what it knows about its server and what it may ask of it.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::json::JsonObject;
use fl_base::paths::read_project_index;
use fl_base::{Abort, BoxFuture, Error, Result, hash, task, time};
use fl_computers::pair_code;
use fl_daemon_core::{ProblemCode, RuntimeHandlers, WorkspaceRegistry, refuse_because};
use fl_proto_services::computers::ComputerErrorCode;
use fl_proto_services::remote::REMOTE_COOKIE;
use fl_proto_services::server::{
    LinkDevice, LinkFrame, LinkStatus, ServerLinkState, SharedProject,
};
use serde_json::Value;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::timeout;

use super::hub_frames as frames;
use super::link_store::{LinkStore, SavedLink};
use crate::http::{client, lock};

const FORWARD: Duration = Duration::from_secs(120);
pub(crate) const CONNECT: Duration = Duration::from_secs(15);

/// What the link needs from the daemon.
pub struct LinkClientOptions {
    pub profile: PathBuf,
    pub version: String,
    pub registry: Arc<WorkspaceRegistry>,
    pub command_timeout: Duration,
    /// Told about every change of `state()`.
    pub changed: Arc<dyn Fn(ServerLinkState) + Send + Sync>,
    /// The link is up and the server's folders are known.
    pub online: Arc<dyn Fn() + Send + Sync>,
}

pub(crate) type Forward = oneshot::Sender<std::result::Result<Value, String>>;
pub(crate) type Runtimes = HashMap<String, (u64, Arc<dyn RuntimeHandlers>)>;

pub(crate) struct State {
    pub store: LinkStore,
    shared: Vec<String>,
    pub status: LinkStatus,
    pub error: Option<String>,
    /// Frames to the server while the socket is open.
    pub socket: Option<mpsc::UnboundedSender<String>>,
    /// Stops the running connection loop.
    pub stop: Option<Abort>,
    pub forwards: HashMap<String, Forward>,
    pub runtimes: Runtimes,
    pub next: u64,
    /// The sessions the server started, by folder.
    pub sessions: HashMap<String, HashSet<String>>,
    /// What the server listed last: its folders as `projects.list` answered them.
    pub projects: Vec<JsonObject>,
}

/// The computer's side of the link: one outbound WebSocket to the server, calls in, forwards out.
pub struct LinkClient {
    pub(crate) options: LinkClientOptions,
    pub(crate) state: Mutex<State>,
    /// Ticks at every change of the status.
    changes: watch::Sender<u64>,
}

fn refused_link(reason: ComputerErrorCode, message: impl Into<String>) -> Error {
    refuse_because(409, ProblemCode::CommandRefused, message, Some(reason))
}

/// The origin of a server address: https, or plain http on this computer only.
pub(crate) fn server_origin(address: &str) -> Result<String> {
    let parsed = url::Url::parse(address).ok().filter(|url| {
        let loopback = matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
        url.scheme() == "https" || (url.scheme() == "http" && loopback)
    });
    parsed
        .map(|url| url.origin().ascii_serialization())
        .ok_or_else(|| {
            let message = "Use the https address of the server.";
            refused_link(ComputerErrorCode::BadAddress, message)
        })
}

impl LinkClient {
    pub fn new(options: LinkClientOptions) -> Arc<Self> {
        let store = LinkStore::open(&options.profile);
        let shared = store.saved.as_ref().map(|saved| saved.shared.clone());
        Arc::new(Self {
            state: Mutex::new(State {
                store,
                shared: shared.unwrap_or_default(),
                status: LinkStatus::None,
                error: None,
                socket: None,
                stop: None,
                forwards: HashMap::new(),
                runtimes: HashMap::new(),
                next: 0,
                sessions: HashMap::new(),
                projects: Vec::new(),
            }),
            changes: watch::Sender::new(0),
            options,
        })
    }

    pub fn state(&self) -> ServerLinkState {
        let state = lock(&self.state);
        let saved = state.store.saved.as_ref();
        ServerLinkState {
            status: if saved.is_some() {
                state.status
            } else {
                LinkStatus::None
            },
            url: saved.map(|saved| saved.url.clone()),
            server_name: saved.and_then(|saved| saved.server_name.clone()),
            server_version: saved.and_then(|saved| saved.server_version.clone()),
            shared: state.shared.clone(),
            error: state.error.clone(),
        }
    }

    pub(crate) fn changed(&self) {
        self.changes.send_modify(|version| *version += 1);
        (self.options.changed)(self.state());
    }

    pub(crate) fn set(&self, status: LinkStatus, error: Option<String>) {
        {
            let mut state = lock(&self.state);
            state.status = status;
            state.error = error;
        }
        self.changed();
    }

    /// The folder of the server's Lines home; known from the first link on.
    pub fn home(&self) -> Option<String> {
        lock(&self.state).store.saved.as_ref()?.server_home.clone()
    }

    pub fn linked(&self) -> bool {
        lock(&self.state).store.saved.is_some()
    }

    pub fn online(&self) -> bool {
        lock(&self.state).socket.is_some()
    }

    /// What the server listed last.
    pub fn projects(&self) -> Vec<JsonObject> {
        lock(&self.state).projects.clone()
    }

    /// Connects a saved link when the daemon starts.
    pub fn start(self: &Arc<Self>) {
        let start = {
            let state = lock(&self.state);
            state.store.saved.is_some() && state.stop.is_none()
        };
        if start {
            self.run();
        }
    }

    fn halt(&self) {
        let mut state = lock(&self.state);
        if let Some(stop) = state.stop.take() {
            stop.abort(Error::cancelled());
        }
        state.socket = None;
    }

    fn run(self: &Arc<Self>) {
        self.halt();
        let stop = Abort::new();
        lock(&self.state).stop = Some(stop.clone());
        task::spawn(
            "server link",
            super::link_session::keep_up(Arc::clone(self), stop),
        );
    }

    /// Exchanges the pairing code for a device secret and keeps the link up.
    pub fn connect(
        self: &Arc<Self>,
        address: String,
        code: String,
    ) -> BoxFuture<'static, Result<()>> {
        let this = Arc::clone(self);
        Box::pin(async move {
            if this.linked() {
                return Err(Error::invalid(
                    "This computer is already linked. Disconnect first.",
                ));
            }
            let origin = server_origin(&address)?;
            let (device_id, secret) = pair_code(origin.clone(), code).await?;
            let secret = secret
                .get(device_id.len() + 1..)
                .unwrap_or_default()
                .to_owned();
            let saved = SavedLink {
                url: origin,
                device_id,
                server_name: None,
                server_version: None,
                server_home: None,
                shared: Vec::new(),
            };
            let written = lock(&this.state).store.save(saved, Some(secret));
            written.await?;
            let mut changes = this.changes.subscribe();
            this.run();
            let settled = async {
                loop {
                    let status = this.state().status;
                    if matches!(status, LinkStatus::Online | LinkStatus::Refused) {
                        return status;
                    }
                    if changes.changed().await.is_err() {
                        return status;
                    }
                }
            };
            let status = timeout(CONNECT, settled).await.map_err(|_| {
                let message = "The server did not answer in time.";
                refused_link(ComputerErrorCode::Unreachable, message)
            })?;
            if status != LinkStatus::Online {
                let error = this.state().error;
                let message = error.unwrap_or_else(|| "The server refused the link.".into());
                return Err(refused_link(ComputerErrorCode::Refused, message));
            }
            Ok(())
        })
    }

    /// Closes the link when the daemon stops; the secret stays for the next start.
    pub fn stop(&self) {
        self.halt();
    }

    /// Forgets the secret and asks the server to drop this device.
    pub fn disconnect(self: &Arc<Self>) -> BoxFuture<'static, Result<()>> {
        let this = Arc::clone(self);
        Box::pin(async move {
            let (saved, cookie) = {
                let state = lock(&this.state);
                (state.store.saved.clone(), state.store.cookie())
            };
            this.halt();
            {
                let mut state = lock(&this.state);
                state.store.forget();
                state.shared.clear();
                state.status = LinkStatus::None;
                state.error = None;
            }
            this.changed();
            let (Some(saved), Some(cookie)) = (saved, cookie) else {
                return Ok(());
            };
            let id = fl_base::strings::encode_uri_component(&saved.device_id);
            let _ = client()?
                .delete(format!("{}/api/devices/{id}", saved.url))
                .header("cookie", format!("{REMOTE_COOKIE}={cookie}"))
                .header("origin", &saved.url)
                .timeout(CONNECT)
                .send()
                .await;
            Ok(())
        })
    }

    /// The saved local projects by folder, with their names.
    fn local_projects(&self) -> Result<HashMap<String, String>> {
        Ok(read_project_index(&self.options.profile)?
            .projects
            .into_iter()
            .filter(|project| project.location.is_none())
            .map(|project| (project.path.to_string_lossy().into_owned(), project.name))
            .collect())
    }

    pub(crate) fn shared_projects(&self) -> Vec<SharedProject> {
        let names = self.local_projects().unwrap_or_default();
        let shared = lock(&self.state).shared.clone();
        shared
            .into_iter()
            .map(|path| SharedProject {
                name: names.get(&path).unwrap_or(&path).clone(),
                path,
            })
            .collect()
    }

    /// Which of the saved local projects the server may reach.
    pub fn share(self: &Arc<Self>, paths: Vec<String>) -> BoxFuture<'static, Result<()>> {
        let this = Arc::clone(self);
        Box::pin(async move {
            let known = this.local_projects()?;
            if let Some(path) = paths.iter().find(|path| !known.contains_key(*path)) {
                return Err(Error::invalid(format!("{path} is not a saved project.")));
            }
            let written = {
                let mut state = lock(&this.state);
                let Some(mut saved) = state.store.saved.clone() else {
                    return Err(Error::invalid("This computer is not linked."));
                };
                let mut unique: Vec<String> = Vec::new();
                for path in &paths {
                    if !unique.contains(path) {
                        unique.push(path.clone());
                    }
                }
                state.shared = unique;
                saved.shared = paths;
                state.store.save(saved, None)
            };
            written.await?;
            let projects = this.shared_projects();
            this.send(&LinkFrame::Shared { projects });
            this.changed();
            Ok(())
        })
    }

    pub(crate) fn send(&self, frame: &LinkFrame) {
        if let Some(socket) = &lock(&self.state).socket {
            let _ = socket.send(frames::text(frame));
        }
    }

    /// Runs a command at the server: `workspace` selects a folder, none means the Lines home. The
    /// command leaves at the call.
    pub fn forward(
        self: &Arc<Self>,
        command: JsonObject,
        workspace: Option<String>,
    ) -> BoxFuture<'static, Result<Value>> {
        let id = hash::uuid();
        let mut frame = JsonObject::new();
        if let Some(workspace) = workspace {
            frame.insert("workspace".into(), workspace.into());
        }
        frame.insert("command".into(), Value::Object(command));
        let (send, receive) = oneshot::channel();
        {
            let mut state = lock(&self.state);
            let Some(socket) = state.socket.clone() else {
                return Box::pin(async { Err(Error::invalid("The server is offline.")) });
            };
            state.forwards.insert(id.clone(), send);
            let _ = socket.send(frames::text(&LinkFrame::Forward {
                id: id.clone(),
                command: frame,
            }));
        }
        let this = Arc::clone(self);
        Box::pin(async move {
            match timeout(FORWARD, receive).await {
                Ok(Ok(outcome)) => outcome.map_err(Error::invalid),
                Ok(Err(_)) => Err(Error::invalid("The server went offline.")),
                Err(_) => {
                    lock(&this.state).forwards.remove(&id);
                    Err(Error::invalid("The server did not answer in time."))
                }
            }
        })
    }

    /// Every relayed message of a session the server started is the server's to see.
    pub fn observe(&self, cwd: &str, message: &JsonObject) {
        let mine = {
            let state = lock(&self.state);
            let Some(ids) = state.sessions.get(cwd) else {
                return;
            };
            state.shared.iter().any(|shared| shared == cwd)
                && match frames::string(message, "sessionId") {
                    Some(session) => ids.contains(session),
                    None => frames::string(message, "type") == Some("runtime.exhausted"),
                }
        };
        if mine {
            self.send(&LinkFrame::Event {
                project: cwd.to_owned(),
                message: message.clone(),
            });
        }
    }

    /// The person was active on this computer.
    pub fn activity(&self) {
        self.send(&LinkFrame::Activity {
            at: time::now_iso(),
            device: LinkDevice::Desktop,
        });
    }

    pub(crate) fn shares(&self, project: &str) -> bool {
        lock(&self.state)
            .shared
            .iter()
            .any(|shared| shared == project)
    }

    /// Asks the server for its folders and remembers them.
    pub(crate) async fn list_projects(self: &Arc<Self>) -> Result<Vec<JsonObject>> {
        let command = JsonObject::from_iter([("type".to_owned(), "projects.list".into())]);
        let mut reply = self.forward(command, None).await?;
        let listed = reply.get_mut("projects").map(Value::take);
        let projects: Vec<JsonObject> = listed
            .and_then(|projects| fl_base::json::from_value(projects).ok())
            .ok_or_else(|| Error::invalid("The server sent no projects."))?;
        lock(&self.state).projects.clone_from(&projects);
        Ok(projects)
    }
}
