//! The server's side of the links: one WebSocket per linked computer, calls out, forwards in.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::json::{self, JsonObject};
use fl_base::paths::canonical_path;
use fl_base::redact::redact;
use fl_base::{BoxFuture, Error, Result, hash, task};
use fl_daemon_core::{
    Attachment, OpenSocket, ProblemCode, RingEntry, Socket, SocketHandler, WorkspaceRegistry,
    WorkspaceSink, command_timeout, refuse, wire_command,
};
use fl_proto_services::server::{LinkFrame, ServerComputer, SharedProject};
use serde_json::{Value, json};
use tokio::sync::oneshot;
use tokio::time::timeout;

use super::hub_frames as frames;
use crate::devices::Devices;
use crate::http::lock;
use crate::storage::{Kind, Storage};

const CALL: Duration = Duration::from_secs(60);
const GOING_AWAY: u16 = 1001;
const POLICY: u16 = 1008;

/// Takes a message of a folder of a computer: the observing id, the folder, the message.
type ObserveLink = Arc<dyn Fn(&str, &str, &JsonObject) + Send + Sync>;
/// Told that a computer, by its id, came online or left.
type Presence = Arc<dyn Fn(&str, bool) + Send + Sync>;

/// What the daemon lends the hub: where Lines lives, what happens to what a computer reports.
pub struct HubHooks {
    pub registry: Arc<WorkspaceRegistry>,
    /// The folder of the Lines home of the server.
    pub home: Arc<dyn Fn() -> Option<String> + Send + Sync>,
    pub observe: ObserveLink,
    pub activity: Arc<dyn Fn() + Send + Sync>,
    pub online: Presence,
    /// `server.*` commands of a forward frame.
    pub execute: Arc<dyn Fn(Value) -> BoxFuture<'static, Result<Value>> + Send + Sync>,
    pub command_timeout: Duration,
}

type Call = oneshot::Sender<std::result::Result<Value, String>>;

struct Link {
    /// Tells this socket of the computer from one that replaced it.
    number: u64,
    socket: Socket,
    name: String,
    calls: HashMap<String, Call>,
    /// The folders whose messages go to the computer.
    attached: HashMap<String, Attachment>,
}

#[derive(Default)]
struct Links {
    open: HashMap<String, Link>,
    next: u64,
}

/// The server's side of the computer links.
pub struct LinkHub {
    storage: Arc<Storage>,
    devices: Arc<Devices>,
    hooks: HubHooks,
    links: Mutex<Links>,
}

/// Sends what a folder of the server says over the link.
struct Push {
    socket: Socket,
    workspace: String,
}

impl WorkspaceSink for Push {
    fn deliver(&self, entry: &RingEntry) {
        let workspace = json::quote(&self.workspace);
        self.socket.text(format!(
            r#"{{"type":"push","workspace":{workspace},"message":{}}}"#,
            entry.line
        ));
    }

    fn close(&self, _: bool) {}
}

/// Releases a link that is over: its folders are let go and its calls fail.
fn release(link: Link) {
    for attachment in link.attached.into_values() {
        attachment.detach(false);
    }
    for call in link.calls.into_values() {
        let _ = call.send(Err(format!("{} went offline", link.name)));
    }
}

struct Handler {
    hub: Arc<LinkHub>,
    device: String,
    number: u64,
    _stream: Box<dyn fl_daemon_core::DeviceConnection>,
}

impl SocketHandler for Handler {
    fn text(&mut self, text: &str) {
        self.hub.message(&self.device, self.number, text);
    }

    fn binary(&mut self, data: &[u8]) {
        self.text(&String::from_utf8_lossy(data));
    }

    fn closed(&mut self, _: u16) {
        self.hub.closed(&self.device, self.number);
    }
}

impl LinkHub {
    pub(crate) fn new(storage: Arc<Storage>, devices: Arc<Devices>, hooks: HubHooks) -> Arc<Self> {
        Arc::new(Self {
            storage,
            devices,
            hooks,
            links: Mutex::default(),
        })
    }

    /// The computers that were ever linked and still are paired.
    pub fn computers(&self) -> Vec<ServerComputer> {
        let devices = self.storage.devices();
        let links = lock(&self.links);
        devices
            .into_iter()
            .filter(|device| device.kind == Some(Kind::Computer))
            .map(|device| ServerComputer {
                online: links.open.contains_key(&device.id),
                id: device.id,
                name: device.label,
                last_seen_at: device.last_seen_at,
                projects: device.shared.unwrap_or_default(),
            })
            .collect()
    }

    /// The computer a local project belongs to, by what the computer shared.
    pub fn computer_for(&self, project: &str) -> Option<ServerComputer> {
        self.computers()
            .into_iter()
            .find(|computer| computer.projects.iter().any(|p| p.path == project))
    }

    fn observe(&self, computer: &str, project: &str, message: &JsonObject) {
        let id = format!("link_{computer}:{project}");
        (self.hooks.observe)(&id, project, message);
    }

    /// Runs one daemon command on the computer; resolves with the runtime's response document.
    pub fn call(
        self: &Arc<Self>,
        project: String,
        command: JsonObject,
    ) -> BoxFuture<'static, Result<Value>> {
        let this = Arc::clone(self);
        Box::pin(async move {
            let computer = this.computer_for(&project);
            let name = computer
                .as_ref()
                .map_or("the computer", |c| c.name.as_str());
            let offline = || {
                let message = format!("Waiting for {name} to come online");
                refuse(409, ProblemCode::CommandRefused, message)
            };
            let computer_id = computer
                .as_ref()
                .map(|c| c.id.clone())
                .ok_or_else(offline)?;
            if !lock(&this.links).open.contains_key(&computer_id) {
                return Err(offline());
            }
            let kind = frames::string(&command, "type")
                .unwrap_or_default()
                .to_owned();
            // A task of a line is the line's from its first message, as for a local project.
            if kind == "run" && frames::string(&command, "origin") == Some("lines") {
                this.observe(&computer_id, &project, &command);
            }
            let id = hash::uuid();
            let (send, receive) = oneshot::channel();
            {
                let mut links = lock(&this.links);
                let link = links.open.get_mut(&computer_id).ok_or_else(offline)?;
                link.calls.insert(id.clone(), send);
                link.socket.text(frames::text(&LinkFrame::Call {
                    id: id.clone(),
                    project,
                    command,
                }));
            }
            match timeout(command_timeout(&kind, CALL), receive).await {
                Ok(Ok(Ok(value))) => Ok(value),
                Ok(Ok(Err(error))) => Err(refuse(409, ProblemCode::CommandRefused, error)),
                Ok(Err(_)) => Err(offline()),
                Err(_) => {
                    if let Some(link) = lock(&this.links).open.get_mut(&computer_id) {
                        link.calls.remove(&id);
                    }
                    let message = "The computer did not answer in time";
                    Err(refuse(504, ProblemCode::CommandTimeout, message))
                }
            }
        })
    }

    /// Accepts a computer's socket; a second connection of the same computer replaces the first.
    pub(crate) fn socket(self: &Arc<Self>, device: String) -> OpenSocket {
        let hub = Arc::clone(self);
        Box::new(move |socket: Socket| {
            let name = hub
                .storage
                .device(&device)
                .map_or_else(|| "Computer".to_owned(), |device| device.label);
            let (number, replaced) = {
                let mut links = lock(&hub.links);
                links.next += 1;
                let number = links.next;
                let link = Link {
                    number,
                    socket: socket.clone(),
                    name,
                    calls: HashMap::new(),
                    attached: HashMap::new(),
                };
                (number, links.open.insert(device.clone(), link))
            };
            if let Some(old) = replaced {
                old.socket.close(GOING_AWAY, "replaced");
                release(old);
            }
            let close = socket.clone();
            let stream = hub.devices.connect(
                &device,
                Box::new(move || close.close(POLICY, "revoked")),
                Arc::new(|| {}),
            );
            Box::new(Handler {
                hub,
                device,
                number,
                _stream: stream,
            })
        })
    }

    fn closed(&self, device: &str, number: u64) {
        let link = {
            let mut links = lock(&self.links);
            if links
                .open
                .get(device)
                .is_none_or(|link| link.number != number)
            {
                return;
            }
            links.open.remove(device)
        };
        if let Some(link) = link {
            release(link);
            (self.hooks.online)(device, false);
        }
    }

    fn message(self: &Arc<Self>, device: &str, number: u64, raw: &str) {
        let socket = lock(&self.links)
            .open
            .get(device)
            .filter(|link| link.number == number)
            .map(|link| link.socket.clone());
        let Some(socket) = socket else { return };
        let Some(frame) = frames::read(raw) else {
            socket.close(POLICY, "invalid frame");
            return;
        };
        match frame {
            LinkFrame::Hello { shared, .. } => {
                (self.hooks.online)(device, true);
                self.share(device, shared);
            }
            LinkFrame::Shared { projects } => self.share(device, projects),
            LinkFrame::Result {
                id,
                ok,
                value,
                error,
            } => {
                let call = lock(&self.links)
                    .open
                    .get_mut(device)
                    .and_then(|link| link.calls.remove(&id));
                if let Some(call) = call {
                    let _ = call.send(if ok {
                        Ok(value.unwrap_or_default())
                    } else {
                        Err(error.unwrap_or_else(|| "Not allowed".into()))
                    });
                }
            }
            LinkFrame::Event { project, message } => {
                if self.computer_for(&project).is_some_and(|c| c.id == device) {
                    self.observe(device, &project, &message);
                }
            }
            LinkFrame::Activity { .. } => (self.hooks.activity)(),
            LinkFrame::Forward { id, command } => {
                let hub = Arc::clone(self);
                let device = device.to_owned();
                task::spawn(
                    "link forward",
                    Box::pin(async move {
                        let outcome = hub
                            .forward(&device, number, Value::Object(command))
                            .await
                            .map_err(|error| redact(&error.message).into_owned());
                        socket.text(frames::text(&frames::result(id, outcome)));
                    }),
                );
            }
            LinkFrame::Ping => socket.text(frames::text(&LinkFrame::Pong)),
            _ => {}
        }
    }

    fn share(&self, device: &str, projects: Vec<SharedProject>) {
        self.storage
            .update_device(device, |device| device.shared = Some(projects));
        let saved = self.storage.save_devices();
        task::spawn(
            "shared projects",
            Box::pin(async move {
                let _ = saved.await;
            }),
        );
    }

    /// A command of the computer for the server: `server.*`, or one for the Lines home or a folder.
    async fn forward(&self, device: &str, number: u64, frame: Value) -> Result<Value> {
        let invalid = || Error::invalid("invalid command");
        let Value::Object(mut frame) = frame else {
            return Err(invalid());
        };
        let workspace = match frame.shift_remove("workspace") {
            None => None,
            Some(Value::String(folder)) => Some(folder),
            Some(_) => return Err(invalid()),
        };
        let command = frame.shift_remove("command").filter(Value::is_object);
        let command = command.ok_or_else(invalid)?;
        if command["type"]
            .as_str()
            .is_some_and(|kind| kind.starts_with("server."))
        {
            return (self.hooks.execute)(command).await;
        }
        let command = wire_command(command).map_err(|issue| Error::invalid(issue.message))?;
        let home = (self.hooks.home)();
        let folder = workspace.or_else(|| home.clone()).unwrap_or_default();
        let cwd = canonical_path(Path::new(&folder))?;
        let cwd = cwd.to_string_lossy().into_owned();
        if home.as_deref() != Some(cwd.as_str()) && !self.saved(&cwd)? {
            return Err(Error::invalid("Not allowed"));
        }
        let target = self.hooks.registry.open(json!({ "cwd": cwd }))?;
        {
            let mut links = lock(&self.links);
            if let Some(link) = links.open.get_mut(device).filter(|l| l.number == number)
                && !link.attached.contains_key(&cwd)
            {
                let sink = Arc::new(Push {
                    socket: link.socket.clone(),
                    workspace: cwd.clone(),
                });
                let attached = target.attach(&format!("link-{device}"), false, None, sink);
                link.attached.insert(cwd, attached);
            }
        }
        let line = target
            .request(command, self.hooks.command_timeout, None)
            .await?;
        json::parse(&line)
    }

    fn saved(&self, cwd: &str) -> Result<bool> {
        Ok(fl_base::paths::read_project_index(&self.storage.profile)?
            .projects
            .iter()
            .any(|project| project.path.to_string_lossy() == cwd))
    }
}
