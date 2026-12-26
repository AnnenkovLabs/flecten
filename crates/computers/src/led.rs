//! The daemon side of chats led on other computers: it carries what a runtime here asks there.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, Weak};

use fl_base::json::JsonObject;
use fl_base::redact::redact;
use fl_base::{Abort, BoxFuture, Error, Result, Serializer};
use fl_daemon_core::{ProblemCode, refuse, refused};
use fl_move::moves_dir;
use fl_proto_services::computers::{ComputerLoad, ComputerStatus, ProjectTrustMark};
use serde_json::{Value, json};
use tokio::task::JoinHandle;

use crate::computers::Hub;
use crate::connection::Connection;
use crate::led_store::LedStore;
use crate::led_wire::{Direction, Ending, LedRequest};
use crate::move_files::{Side, transfer};
use crate::util::{computer_name, lock};

#[derive(Default)]
pub(crate) struct Deliveries {
    /// What each computer looked like when it was last asked.
    pub(crate) seen: HashMap<String, String>,
    pub(crate) queues: HashMap<String, Arc<Serializer>>,
    pub(crate) queued: HashSet<String>,
    /// Leaders that were busy, and the computer whose news waits for them.
    pub(crate) waiting: HashMap<String, String>,
    pub(crate) tasks: Vec<JoinHandle<()>>,
}

pub(crate) struct Led {
    pub(crate) hub: Arc<Hub>,
    pub(crate) store: LedStore,
    pub(crate) stop: Abort,
    pub(crate) deliveries: Mutex<Deliveries>,
    pub(crate) this: Weak<Led>,
}

/// Cores left over, to one decimal.
fn free(load: Option<&ComputerLoad>) -> Value {
    let Some(load) = load else { return Value::Null };
    let free = (load.cores as f64 * (1.0 - load.cpu) * 10.0).round() / 10.0;
    if free.fract() == 0.0 {
        json!(free as i64)
    } else {
        json!(free)
    }
}

fn object(value: Value) -> JsonObject {
    match value {
        Value::Object(fields) => fields,
        _ => JsonObject::new(),
    }
}

impl Led {
    pub(crate) fn new(hub: Arc<Hub>) -> Arc<Self> {
        let store = LedStore::new(&hub.options.profile, Arc::clone(&hub.options.log));
        Arc::new_cyclic(|this| Self {
            hub,
            store,
            stop: Abort::new(),
            deliveries: Mutex::default(),
            this: this.clone(),
        })
    }

    pub(crate) async fn stop(&self) {
        self.stop.cancel();
        let tasks = std::mem::take(&mut lock(&self.deliveries).tasks);
        for task in tasks {
            let _ = task.await;
        }
        self.store.settled().await;
    }

    pub(crate) fn handle(&self, input: Value) -> BoxFuture<'static, Result<JsonObject>> {
        let this = self.this.upgrade();
        Box::pin(async move {
            let answered = async {
                let this = this.ok_or_else(|| Error::internal("The daemon is stopping."))?;
                this.answer(LedRequest::parse(input)?).await
            };
            answered.await.map_err(|error| {
                if refused(&error).is_some() {
                    return error;
                }
                let message = redact(&error.message).into_owned();
                refuse(409, ProblemCode::CommandRefused, message)
            })
        })
    }

    async fn answer(&self, request: LedRequest) -> Result<JsonObject> {
        let store = &self.store;
        let signal = &self.stop;
        signal.check()?;
        let value = match request {
            LedRequest::Computers { leader_cwd } => {
                let computers: Vec<Value> = self
                    .hub
                    .connections()
                    .iter()
                    .map(|connection| self.described(connection, &leader_cwd))
                    .collect();
                json!({
                    "self": {
                        "name": computer_name(),
                        "freeCores": free(self.hub.load().as_ref()),
                        "running": (self.hub.options.running)(),
                    },
                    "computers": computers,
                })
            }
            LedRequest::Command {
                computer,
                cwd,
                command,
            } => json!({ "reply": self.command(&computer, &cwd, command).await? }),
            LedRequest::Folder {
                computer,
                id,
                leader_cwd,
            } => {
                let path = format!("{id}/folder");
                let body = Some(json!({ "name": leader_cwd }));
                let post = reqwest::Method::POST;
                let made = self.peer(&computer, post, &path, body).await?;
                let cwd = made["cwd"]
                    .as_str()
                    .filter(|cwd| !cwd.is_empty())
                    .ok_or_else(|| Error::invalid("The computer made no folder."))?
                    .to_owned();
                store
                    .keep_folder(&computer, &leader_cwd, cwd.clone())
                    .await?;
                json!({ "cwd": cwd })
            }
            LedRequest::Transfer {
                computer,
                id,
                direction,
                file,
            } => {
                let here = Side::Local(moves_dir(&self.hub.options.profile, &id)?);
                let there = Side::Peer(self.online(&computer)?, id);
                let (from, to) = match direction {
                    Direction::Send => (here, there),
                    Direction::Fetch => (there, here),
                };
                transfer(&[file], from, to, signal, &|_| {}).await?;
                json!({})
            }
            LedRequest::Clean { computer, id } => {
                let package = moves_dir(&self.hub.options.profile, &id)?;
                match tokio::fs::remove_dir_all(package).await {
                    Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                        return Err(error.into());
                    }
                    _ => {}
                }
                // A package left on a computer that is away is removed there a day later.
                let delete = reqwest::Method::DELETE;
                let _ = self.peer(&computer, delete, &id, None).await;
                json!({})
            }
            LedRequest::Record { entry } => {
                store.put(*entry).await?;
                json!({})
            }
            LedRequest::Entries { leader_cwd } => {
                let chats = store.chats();
                // A chat deleted over there changes nothing the computer tells by itself.
                let computers: HashSet<&str> =
                    chats.iter().map(|entry| entry.computer.as_str()).collect();
                computers.into_iter().for_each(|id| self.schedule(id));
                let entries: Vec<Value> = chats
                    .iter()
                    // One being taken away is no chat any more.
                    .filter(|entry| {
                        entry.leader_cwd == leader_cwd && entry.end != Some(Ending::Drop)
                    })
                    .map(|entry| {
                        let mut value = json!(entry);
                        value["online"] = self.online(&entry.computer).is_ok().into();
                        value
                    })
                    .collect();
                json!({ "entries": entries })
            }
            LedRequest::End { chats, drop } => {
                let ending: Vec<_> = store
                    .chats()
                    .into_iter()
                    .filter(|entry| chats.contains(&entry.chat))
                    .collect();
                for entry in &ending {
                    let end = if drop {
                        Ending::Drop
                    } else {
                        entry.end.unwrap_or(Ending::Stop)
                    };
                    store
                        .patch(&entry.chat, |entry| entry.end = Some(end))
                        .await?;
                }
                let computers: HashSet<&str> =
                    ending.iter().map(|entry| entry.computer.as_str()).collect();
                futures_util::future::join_all(computers.into_iter().map(|id| self.run(id))).await;
                let open: HashSet<String> = store
                    .chats()
                    .into_iter()
                    .filter(|entry| entry.end.is_some())
                    .map(|entry| entry.chat)
                    .collect();
                let delivered: Vec<&String> =
                    chats.iter().filter(|chat| !open.contains(*chat)).collect();
                json!({ "delivered": delivered })
            }
            LedRequest::Forget { leader } => {
                self.forget(&leader);
                store.remove(|entry| entry.leader == leader).await?;
                json!({})
            }
        };
        Ok(object(value))
    }

    pub(crate) fn online(&self, id: &str) -> Result<Arc<Connection>> {
        self.hub
            .connection(id)
            .filter(|connection| connection.status() == ComputerStatus::Online)
            .ok_or_else(|| Error::internal("The computer is offline."))
    }

    fn described(&self, connection: &Connection, leader_cwd: &str) -> Value {
        let computer = connection.computer();
        let load = computer.load.as_ref();
        let projects: Vec<Value> = connection
            .projects()
            .into_iter()
            .filter(|project| project.project_root.is_some() && project.lines != Some(true))
            .map(|project| {
                json!({
                    "path": project.path,
                    "repository": project.repository.flatten(),
                    "trusted": project.trust == ProjectTrustMark::Trusted,
                })
            })
            .collect();
        json!({
            "id": computer.id,
            "name": computer.name,
            "online": computer.status == ComputerStatus::Online,
            "able": computer.features.iter().any(|feature| feature == "chats"),
            "freeCores": free(load),
            "running": load.map(|load| load.running),
            "models": computer.models,
            "projects": projects,
            "made": self.store.made(&computer.id, leader_cwd),
        })
    }
}
