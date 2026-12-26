//! The side of `/api/computer` on the computer that was added: it tells what it is, how busy it
//! is, what folders it has and what runs there.

use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use fl_base::json::JsonObject;
use fl_base::{BoxFuture, Result};
use fl_daemon_core::{Connect, DeviceConnection, OpenSocket, Socket, SocketHandler, Workspace};
use fl_proto_services::computers::{
    COMPUTER_FEATURES, ComputerActivity, ComputerFrame, ComputerProject,
};
use serde_json::Value;

use crate::load::{LoadWatch, watch_load};
use crate::models::ModelList;
use crate::util::{computer_name, lock};
use crate::waits::WorkspaceWaits;
use crate::wake::hardware_addresses;

mod sockets;

mod activity;

const PROJECTS: Duration = Duration::from_millis(500);
const ACTIVITY: Duration = Duration::from_millis(100);
const INDEX_EVENTS: [&str; 3] = ["session.started", "session.finished", "session.titled"];
const ACTIVITY_EVENTS: [&str; 12] = [
    "status",
    "agent.exit",
    "session.started",
    "session.finished",
    "error",
    "session.state",
    "approval.requested",
    "approval.resolved",
    "question.requested",
    "question.resolved",
    "run.interrupted",
    "worker.event",
];

/// What presence tells, from the daemon around it.
pub struct PresenceOptions {
    /// See `peer_projects`.
    pub projects: Arc<dyn Fn() -> BoxFuture<'static, Result<Vec<ComputerProject>>> + Send + Sync>,
    pub version: String,
    pub epoch: String,
    /// Where the listener answers right now.
    pub addresses: Arc<dyn Fn() -> Vec<String> + Send + Sync>,
    /// See `profile_models`.
    pub models: ModelList,
}

struct Client {
    id: u64,
    socket: Socket,
    projects: Option<String>,
    activity: String,
}

struct Folder {
    id: String,
    cwd: String,
    running: Vec<String>,
    waits: WorkspaceWaits,
}

#[derive(Default)]
struct State {
    clients: Vec<Client>,
    next: u64,
    folders: Vec<Folder>,
    activity_scheduled: bool,
    /// The newest request for a folder list; older timers do nothing.
    projects_turn: u64,
    projects_scheduled: bool,
    building: bool,
    rebuild: bool,
    watch: Option<LoadWatch>,
    /// The last frame of each kind that was told, so a computer connecting later gets it too.
    load: String,
    models: String,
    addresses: Vec<String>,
}

impl State {
    fn broadcast(&self, frame: &str) {
        for client in &self.clients {
            client.socket.text(frame.to_owned());
        }
    }

    fn running(&self) -> u64 {
        self.folders
            .iter()
            .map(|folder| folder.running.len() as u64)
            .sum()
    }

    fn rest(&mut self) {
        self.watch = None;
        self.load.clear();
        self.models.clear();
    }

    fn activity(&mut self) {
        let mut activity = Vec::new();
        for folder in &self.folders {
            let waits = folder.waits.snapshot();
            let idle = waits
                .iter()
                .map(|(id, ..)| id)
                .filter(|id| !folder.running.contains(id));
            for id in folder.running.iter().chain(idle) {
                let wait = waits.iter().find(|(waiting, ..)| waiting == id);
                activity.push(ComputerActivity {
                    cwd: folder.cwd.clone(),
                    session_id: id.clone(),
                    running: folder.running.contains(id),
                    approvals: wait.map_or(0, |wait| wait.1),
                    questions: wait.map_or(0, |wait| wait.2),
                });
            }
        }
        let frame = frame(&ComputerFrame::Activity { activity });
        for client in &mut self.clients {
            if client.projects.is_some() && client.activity != frame {
                client.activity.clone_from(&frame);
                client.socket.text(frame.clone());
            }
        }
    }
}

fn frame(frame: &ComputerFrame) -> String {
    serde_json::to_string(frame).unwrap_or_default()
}

/// How the other side names this system.
fn platform() -> &'static str {
    match std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        other => other,
    }
}

/// The sockets of the computers that added this one.
pub struct Presence {
    options: PresenceOptions,
    state: Mutex<State>,
    this: Weak<Presence>,
}

impl Presence {
    pub fn new(options: PresenceOptions) -> Arc<Self> {
        Arc::new_cyclic(|this| Self {
            options,
            state: Mutex::default(),
            this: this.clone(),
        })
    }

    fn addresses(&self) -> Vec<String> {
        let mut addresses = (self.options.addresses)();
        addresses.truncate(16);
        addresses
    }

    /// Agents at work on this computer.
    pub fn running(&self) -> u64 {
        lock(&self.state).running()
    }

    /// The folders or chats changed.
    pub fn refresh(&self) {
        let turn = {
            let mut state = lock(&self.state);
            if state.clients.is_empty() {
                return;
            }
            state.projects_turn += 1;
            state.projects_scheduled = true;
            state.projects_turn
        };
        let this = self.this.clone();
        fl_base::task::spawn(
            "computer folders",
            Box::pin(async move {
                tokio::time::sleep(PROJECTS).await;
                let Some(presence) = this.upgrade() else {
                    return;
                };
                {
                    let mut state = lock(&presence.state);
                    if state.projects_turn != turn {
                        return;
                    }
                    state.projects_scheduled = false;
                    if state.building {
                        state.rebuild = true;
                        return;
                    }
                }
                presence.tell_projects().await;
            }),
        );
    }

    pub fn stop(&self) {
        let mut state = lock(&self.state);
        state.projects_turn += 1;
        state.activity_scheduled = false;
        state.rest();
        for client in state.clients.drain(..) {
            client.socket.close(1001, "daemon stopping");
        }
        state.folders.clear();
    }

    fn tell_models(&self) -> BoxFuture<'static, ()> {
        let models = (self.options.models)();
        let this = self.this.clone();
        Box::pin(async move {
            let (Some(models), Some(presence)) = (models.await, this.upgrade()) else {
                return;
            };
            let mut state = lock(&presence.state);
            let told = frame(&ComputerFrame::Models { models });
            if state.clients.is_empty() || told == state.models {
                return;
            }
            state.models = told;
            state.broadcast(&state.models);
        })
    }

    fn tell_projects(&self) -> BoxFuture<'static, ()> {
        let this = self.this.clone();
        Box::pin(async move {
            loop {
                let Some(presence) = this.upgrade() else {
                    return;
                };
                {
                    let mut state = lock(&presence.state);
                    if state.clients.is_empty() {
                        return;
                    }
                    state.building = true;
                }
                // A list that fails is retried at the next change; sockets keep their last one.
                let projects = (presence.options.projects)().await;
                let mut state = lock(&presence.state);
                if let Ok(projects) = projects {
                    let told = frame(&ComputerFrame::Projects { projects });
                    for client in &mut state.clients {
                        if client.projects.as_ref() != Some(&told) {
                            client.projects = Some(told.clone());
                            client.socket.text(told.clone());
                        }
                    }
                    state.activity();
                }
                state.building = false;
                if !std::mem::take(&mut state.rebuild) || state.projects_scheduled {
                    return;
                }
            }
        })
    }
}
