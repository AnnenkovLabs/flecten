//! The `computers.*` commands and what a folder elsewhere leaves to this computer.

use std::sync::Arc;
use std::time::Duration;

use fl_base::json::JsonObject;
use fl_base::{BoxFuture, Code, Error, Result};
use fl_daemon_core::{Problem, Workspace, command_timeout, refused, wire};
use fl_move::refusal_code;
use fl_ports::CommandInput;
use fl_proto_services::computers::ComputerFolders;
use fl_proto_services::server::{ProjectLocation, SERVER_COMMANDS, computer_id};
use serde_json::{Value, json};

use crate::computers::Computers;
use crate::connection::Call;
use crate::ssh_config::ssh_hosts;
use crate::util::command_refused;

mod relay;

const RELAYED: Duration = Duration::from_secs(120);
const INVALID: Code = Code::new("computers_request");

pub(crate) fn invalid() -> Error {
    Error::new(INVALID, "Invalid computers request.")
}

/// A text of `min` to `max` UTF-16 units; nothing when the key is absent.
pub(crate) fn optional(input: Option<&Value>, min: usize, max: usize) -> Result<Option<&str>> {
    match input {
        None => Ok(None),
        Some(Value::String(text)) if (min..=max).contains(&fl_base::utf16::len(text)) => {
            Ok(Some(text))
        }
        Some(_) => Err(invalid()),
    }
}

pub(crate) fn required(input: Option<&Value>, min: usize, max: usize) -> Result<&str> {
    optional(input, min, max)?.ok_or_else(invalid)
}

pub(crate) fn computer(input: Option<&Value>) -> Result<&str> {
    let id = input.and_then(Value::as_str).ok_or_else(invalid)?;
    computer_id(id, "", "id").map_err(|_| invalid())?;
    Ok(id)
}

fn object(value: Value) -> JsonObject {
    match value {
        Value::Object(fields) => fields,
        _ => JsonObject::new(),
    }
}

fn response(request_id: &str, result: Result<JsonObject>) -> JsonObject {
    match result {
        Ok(fields) => {
            let mut reply =
                object(json!({ "type": "response", "requestId": request_id, "ok": true }));
            reply.extend(fields);
            reply
        }
        Err(error) => {
            let code = refusal_code(&error).map(str::to_owned).or_else(|| {
                let reason = refused(&error).and_then(|refused| refused.reason);
                reason.map(|reason| reason.as_str().to_owned())
            });
            let mut reply = wire::failed_response(request_id, &error.message);
            if let Some(code) = code {
                reply.insert("code".into(), code.into());
            }
            reply
        }
    }
}

impl Computers {
    /// Answers what never reaches a runtime; nothing lets the command go its usual way. This is the
    /// part of the daemon commands that belongs to other computers.
    pub fn command(
        &self,
        command: &CommandInput,
        request_id: &str,
        workspace: &Arc<Workspace>,
    ) -> Option<BoxFuture<'static, JsonObject>> {
        let there = matches!(workspace.location(), Some(ProjectLocation::Computer(_)));
        let kind = command.kind();
        let own = OWN.contains(&kind);
        let listed = there && kind == "projects.list";
        if !own && !listed && !(there && SERVER_COMMANDS.contains(&kind)) {
            return None;
        }
        let this = self.this.upgrade()?;
        let command = command.clone();
        let request_id = request_id.to_owned();
        // Its own task: the work goes on although nobody waits for the answer.
        let work = fl_base::task::detached(
            "computers command",
            Box::pin(async move {
                Ok(if own {
                    let result = this.answer(&command).await;
                    response(&request_id, result)
                } else if listed {
                    let result = (this.hub.options.projects)().await;
                    let result = result.map(|projects| object(json!({ "projects": projects })));
                    response(&request_id, result)
                } else {
                    this.relay(command, &request_id).await
                })
            }),
        );
        Some(Box::pin(async move {
            work.await
                .unwrap_or_else(|error| wire::failed_response("", &error.message))
        }))
    }

    async fn answer(self: &Arc<Self>, command: &CommandInput) -> Result<JsonObject> {
        let get = |key: &str| command.get(key);
        let value = match command.kind() {
            "computers.list" => serde_json::to_value(self.hub.state())?,
            "computers.projects" => {
                let known = match get("known") {
                    None => None,
                    Some(Value::Object(known)) => {
                        let valid = known.iter().all(|(id, revision)| {
                            computer_id(id, "", "known").is_ok() && revision.is_number()
                        });
                        if !valid {
                            return Err(invalid());
                        }
                        Some(known)
                    }
                    Some(_) => return Err(invalid()),
                };
                let listed: Vec<Value> = self
                    .hub
                    .connections()
                    .iter()
                    .map(|connection| {
                        let at = known.and_then(|known| known.get(&connection.id));
                        connection.listed(at.and_then(Value::as_u64))
                    })
                    .collect();
                json!({ "computers": listed })
            }
            "computers.pair" => {
                let url = required(get("url"), 1, 2048)?;
                let code = optional(get("code"), 0, 64)?.map(str::to_owned);
                let added = self.pair(url, code).await?;
                json!({ "computer": added.computer() })
            }
            "computers.ssh.hosts" => json!({ "hosts": ssh_hosts(None).await }),
            "computers.ssh" => {
                let host = get("host")
                    .and_then(Value::as_str)
                    .ok_or_else(invalid)?
                    .trim();
                // ssh would read a leading dash as an option of its own.
                if host.is_empty() || fl_base::utf16::len(host) > 255 || host.starts_with('-') {
                    return Err(invalid());
                }
                let install = match get("install") {
                    None => false,
                    Some(Value::Bool(install)) => *install,
                    Some(_) => return Err(invalid()),
                };
                let added = self.ssh(host, install).await?;
                json!({ "computer": added.computer() })
            }
            "computers.update" => {
                let connection = self.connection(computer(get("id"))?)?;
                self.update(&connection).await?;
                json!({ "computer": connection.computer() })
            }
            "computers.rename" => {
                let id = computer(get("id"))?;
                let name = get("name")
                    .and_then(Value::as_str)
                    .ok_or_else(invalid)?
                    .trim();
                if !(1..=80).contains(&fl_base::utf16::len(name)) {
                    return Err(invalid());
                }
                let connection = self.connection(id)?;
                let name = name.to_owned();
                connection
                    .update(|saved| {
                        saved.name = name;
                        saved.named = true;
                    })
                    .await;
                self.changed();
                json!({ "computer": connection.computer() })
            }
            "computers.retry" => {
                let chosen = match get("id") {
                    None => self.hub.connections(),
                    id => vec![self.connection(computer(id)?)?],
                };
                chosen.iter().for_each(|connection| connection.retry());
                json!({})
            }
            "computers.wake" => {
                self.connection(computer(get("id"))?)?.wake().await?;
                json!({})
            }
            "computers.remove" => {
                self.remove(computer(get("id"))?).await?;
                json!({})
            }
            "computers.folders" => {
                let id = computer(get("id"))?;
                let query = optional(get("path"), 1, 4096)?.map_or_else(String::new, |path| {
                    format!("?path={}", fl_base::strings::encode_uri_component(path))
                });
                let call = Call::get(format!("/api/computer/folders{query}"));
                let listed = self.peer(id, call).await?;
                serde_json::to_value(ComputerFolders::parse(listed)?)?
            }
            "computers.projects.add" => {
                let id = computer(get("id"))?;
                let path = required(get("path"), 1, 4096)?;
                let call = Call::new(reqwest::Method::POST, "/api/computer/projects")
                    .json(&json!({ "path": path }));
                let added = self.peer(id, call).await?;
                let project = &added["project"];
                match (project["path"].as_str(), project["name"].as_str()) {
                    (Some(path), Some(name)) => {
                        json!({ "project": { "path": path, "name": name } })
                    }
                    _ => return Err(invalid()),
                }
            }
            "computers.move.look"
            | "computers.move"
            | "computers.move.cancel"
            | "computers.moves" => return self.moves.command(command).await,
            "computers.ports" => {
                let connection = self.connection(computer(get("id"))?)?;
                json!({ "ports": self.forwards.list(&connection).await? })
            }
            kind => {
                let connection = computer(get("id"))?;
                let port = get("port")
                    .and_then(|port| port.as_u64().or_else(|| port.as_str()?.parse().ok()))
                    .and_then(|port| u16::try_from(port).ok())
                    .filter(|port| *port > 0)
                    .ok_or_else(invalid)?;
                let connection = self.connection(connection)?;
                if kind == "computers.ports.open" {
                    json!({ "local": self.forwards.open(&connection, port).await? })
                } else {
                    self.forwards.close(&connection.id, Some(port)).await;
                    json!({})
                }
            }
        };
        Ok(object(value))
    }
}

/// The commands this computer answers whatever folder asks.
const OWN: [&str; 19] = [
    "computers.list",
    "computers.projects",
    "computers.pair",
    "computers.ssh.hosts",
    "computers.ssh",
    "computers.update",
    "computers.rename",
    "computers.retry",
    "computers.wake",
    "computers.remove",
    "computers.folders",
    "computers.projects.add",
    "computers.move.look",
    "computers.move",
    "computers.move.cancel",
    "computers.moves",
    "computers.ports",
    "computers.ports.open",
    "computers.ports.close",
];
