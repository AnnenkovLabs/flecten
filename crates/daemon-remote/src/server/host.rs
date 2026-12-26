//! The commands `server.*` of a server host: its state, its own projects, credentials and a moved
//! Lines.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use fl_base::{Abort, BoxFuture, Error, Result, json};
use fl_config::{CONFIG_FILE, parse_provider_config};
use fl_daemon_core::{ProblemCode, WorkspaceRegistry, refuse};
use fl_ports::CommandInput;
use fl_proto_services::server::{ServerProject, ServerState};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::hub::LinkHub;
use super::hub_frames as frames;
use super::lines_import::{Import, ImportHost, LinesImport};

/// Starting and stopping the Lines home.
type Toggle = Arc<dyn Fn() -> BoxFuture<'static, Result<()>> + Send + Sync>;

/// What the host of a server needs from the daemon.
pub struct ServerHostOptions {
    pub profile: PathBuf,
    pub version: String,
    pub url: String,
    pub name: String,
    pub registry: Arc<WorkspaceRegistry>,
    pub hub: Arc<dyn Fn() -> Option<Arc<LinkHub>> + Send + Sync>,
    pub home: Arc<dyn Fn() -> Option<String> + Send + Sync>,
    pub stop_lines: Toggle,
    pub start_lines: Toggle,
    pub command_timeout: Duration,
}

/// `<profile>/server.json`.
#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Meta {
    #[serde(default)]
    pub migrated_at: Option<String>,
    #[serde(default)]
    pub remotes: BTreeMap<String, String>,
}

fn read_json(path: &Path) -> Result<Option<Value>> {
    match fl_base::fs::read_optional(path, 64 * 1024 * 1024)? {
        Some(bytes) => Ok(Some(json::parse(&String::from_utf8_lossy(&bytes))?)),
        None => Ok(None),
    }
}

pub(crate) fn read_meta(profile: &Path) -> Result<Meta> {
    let broken = |_| Error::invalid("server.json is not valid");
    match read_json(&profile.join("server.json"))? {
        Some(value) => fl_base::json::from_value(value).map_err(broken),
        None => Ok(Meta::default()),
    }
}

pub(crate) async fn save_meta(profile: &Path, meta: &Meta) -> Result<()> {
    let text = serde_json::to_string(meta).map_err(|_| Error::internal("cannot serialize"))?;
    let data = format!("{text}\n").into_bytes();
    let path = profile.join("server.json");
    fl_base::fs::write_atomic(&path, data, Some(0o600), &Abort::new()).await
}

/// How the server names itself: `server.name` of the config, else the hostname.
pub fn server_name(profile: &Path, config: Option<&str>) -> Result<String> {
    let path = match config.filter(|path| !path.is_empty()) {
        Some(path) => PathBuf::from(path),
        None => profile.join(CONFIG_FILE),
    };
    let named = match read_json(&path)? {
        Some(config) => match &config["server"]["name"] {
            Value::Null => None,
            Value::String(name) if (1..=80).contains(&name.chars().count()) => Some(name.clone()),
            _ => return Err(Error::invalid("server.name must be 1 to 80 characters")),
        },
        None => None,
    };
    let host = || Some(fl_base::env::host_name()).filter(|name| !name.is_empty());
    Ok(named.or_else(host).unwrap_or_else(|| "server".into()))
}

/// The server's lines are its own once it has a second line or a line that has talked.
pub(crate) fn has_lines(profile: &Path) -> Result<bool> {
    let lines = profile.join("lines");
    let Some(saved) = read_json(&lines.join("lines.json"))? else {
        return Ok(false);
    };
    let saved = saved
        .as_array()
        .ok_or_else(|| Error::invalid("lines.json is not a list"))?;
    let talked = saved.iter().any(|line| {
        line["id"].as_str().is_some_and(|id| {
            fs::read_to_string(lines.join(id).join("journal.jsonl"))
                .is_ok_and(|journal| !journal.trim().is_empty())
        })
    });
    Ok(saved.len() > 1 || talked)
}

struct Host {
    profile: PathBuf,
    stop: Toggle,
    start: Toggle,
}

impl ImportHost for Host {
    fn refused(&self) -> Result<bool> {
        Ok(read_meta(&self.profile)?.migrated_at.is_some() || has_lines(&self.profile)?)
    }

    fn stop_lines(&self) -> BoxFuture<'static, Result<()>> {
        (self.stop)()
    }

    fn start_lines(&self) -> BoxFuture<'static, Result<()>> {
        (self.start)()
    }

    fn migrated(&self) -> BoxFuture<'static, Result<()>> {
        let profile = self.profile.clone();
        Box::pin(async move {
            let mut meta = read_meta(&profile)?;
            meta.migrated_at = Some(fl_base::time::now_iso());
            save_meta(&profile, &meta).await
        })
    }
}

fn invalid() -> Error {
    refuse(422, ProblemCode::InvalidCommand, "invalid request body")
}

/// The commands `server.*` of a server host.
pub struct ServerHost {
    pub(crate) options: ServerHostOptions,
    import: LinesImport,
}

impl ServerHost {
    pub fn new(options: ServerHostOptions) -> Arc<Self> {
        let host = Host {
            profile: options.profile.clone(),
            stop: Arc::clone(&options.stop_lines),
            start: Arc::clone(&options.start_lines),
        };
        Arc::new(Self {
            import: LinesImport::new(options.profile.clone(), Arc::new(host)),
            options,
        })
    }

    pub fn run(self: &Arc<Self>, command: Value) -> BoxFuture<'static, Result<Value>> {
        let this = Arc::clone(self);
        Box::pin(async move {
            let kind = command["type"].as_str().unwrap_or_default().to_owned();
            let text = |key: &str| command[key].as_str().map(str::to_owned);
            match kind.as_str() {
                "server.state" => Ok(json!(this.state().await?)),
                "server.clone" => {
                    let url = text("url")
                        .filter(|url| (1..=2048).contains(&url.chars().count()))
                        .ok_or_else(invalid)?;
                    let name = match command.get("name") {
                        None => None,
                        Some(Value::String(name)) if (1..=100).contains(&name.chars().count()) => {
                            Some(name.clone())
                        }
                        _ => return Err(invalid()),
                    };
                    this.clone_project(url, name).await
                }
                "server.remove" => this.remove(text("path").ok_or_else(invalid)?).await,
                "server.providers.copy" => this.copy_providers(&command["providers"]).await,
                "server.import" => {
                    let import = Import::parse(command).ok_or_else(invalid)?;
                    this.import.run(import).await
                }
                _ => Err(refuse(
                    422,
                    ProblemCode::InvalidCommand,
                    format!("unknown command: {kind}"),
                )),
            }
        })
    }

    pub async fn state(&self) -> Result<ServerState> {
        let options = &self.options;
        let meta = read_meta(&options.profile)?;
        let projects = fl_base::paths::read_project_index(&options.profile)?
            .projects
            .into_iter()
            .filter(|project| project.location == Some(fl_base::paths::ProjectLocation::Server))
            .map(|project| {
                let path = project.path.to_string_lossy().into_owned();
                ServerProject {
                    remote: meta.remotes.get(&path).cloned(),
                    path,
                    name: project.name,
                }
            })
            .collect();
        let reply = self.request(json!({ "type": "settings.get" })).await?;
        let providers = reply["settings"]["info"]["providers"]
            .as_array()
            .ok_or_else(|| Error::internal("The settings have no providers."))?
            .iter()
            .filter(|provider| provider["apiKeySet"] == Value::Bool(true))
            .filter_map(|provider| provider["id"].as_str().map(str::to_owned))
            .collect();
        Ok(ServerState {
            name: options.name.clone(),
            version: options.version.clone(),
            url: options.url.clone(),
            computers: (options.hub)()
                .map(|hub| hub.computers())
                .unwrap_or_default(),
            projects,
            providers,
            migrated_at: meta.migrated_at,
        })
    }

    /// API-key providers only: a sign-in cannot be moved between machines.
    async fn copy_providers(&self, raw: &Value) -> Result<Value> {
        let mut providers = Vec::new();
        for (id, provider) in raw.as_object().ok_or_else(invalid)? {
            let parsed = parse_provider_config(provider.clone()).map_err(|_| invalid())?;
            providers.push((id, parsed));
        }
        for (id, provider) in &providers {
            if provider.api_key.is_none() {
                return Err(Error::invalid(format!("{id} has no API key to copy.")));
            }
        }
        let reply = self.request(json!({ "type": "settings.get" })).await?;
        let mut config = reply["settings"]["config"].clone();
        let saved = config["providers"]
            .as_object_mut()
            .ok_or_else(|| Error::internal("The settings have no providers."))?;
        for (id, provider) in &providers {
            saved.insert((*id).clone(), json!(provider));
        }
        self.request(json!({ "type": "settings.save", "config": config }))
            .await?;
        let names: Vec<&String> = providers.iter().map(|(id, _)| *id).collect();
        Ok(json!({ "providers": names }))
    }

    /// A command of the Lines home.
    async fn request(&self, command: Value) -> Result<Value> {
        let home = (self.options.home)()
            .ok_or_else(|| Error::invalid("Lines is not running on this server."))?;
        let workspace = self.options.registry.open(json!({ "cwd": home }))?;
        let command = CommandInput::parse(command)?;
        let line = workspace
            .request(command, self.options.command_timeout, None)
            .await?;
        let reply = json::parse(&line)?;
        match frames::failure(&reply) {
            Some(error) => Err(Error::invalid(error.unwrap_or("The command failed."))),
            None => Ok(reply),
        }
    }
}
