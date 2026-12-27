//! Modules that bring messages and events of other services to the lines.

use std::sync::{Arc, Mutex};

use fl_atlas::yaml;
use fl_base::json::JsonObject;
use fl_base::{Abort, Result, hash};
use fl_events::command::RunCommand;
use fl_ports::{LinesModule, ModuleDaemon};
use fl_proto_services::lines::{
    LinesDevice, LinesInput, LinesJournalKind, LinesMessageOrigin, LinesPlugin, LinesPluginStatus,
    LinesTrust,
};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::mpsc;

use crate::jobs::Jobs;
use crate::lock;
use crate::plugin_process::supervise;
use crate::runtime::LinesRuntime;
use crate::wake::Wake;

/// What a plugin writes, one JSON object per line.
#[derive(Deserialize)]
#[serde(
    tag = "type",
    rename_all = "lowercase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum Incoming {
    Inbound {
        channel: String,
        text: String,
        react_to: Option<String>,
    },
    Event {
        event: String,
        data: JsonObject,
    },
}

/// What a plugin reads.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "lowercase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum Outgoing {
    Start {
        config: JsonObject,
    },
    Send {
        channel: String,
        text: String,
        markdown: String,
    },
    React {
        channel: String,
        react_to: String,
        emoji: String,
    },
}

/// A plugin that runs, or tries to.
pub(crate) struct Plugin {
    pub module: String,
    pub revision: String,
    pub daemon: ModuleDaemon,
    pub status: Mutex<LinesPluginStatus>,
    /// What waits to be written. It outlives the process, so a restart loses no message.
    pub write: mpsc::UnboundedSender<Outgoing>,
    pub abort: Abort,
    jobs: Jobs,
}

impl Plugin {
    fn view(&self) -> LinesPlugin {
        let ids = |endpoints: &[fl_ports::DaemonEndpoint]| {
            let ids = endpoints.iter().map(|endpoint| endpoint.id.clone());
            ids.collect::<Vec<_>>()
        };
        LinesPlugin {
            module: self.module.clone(),
            channels: ids(&self.daemon.channels),
            events: ids(&self.daemon.events),
            status: *lock(&self.status),
        }
    }

    fn write(&self, message: Outgoing) {
        // Fails only once the plugin was ended for good.
        let _ = self.write.send(message);
    }
}

/// The plugins by the name of their module.
#[derive(Default)]
pub(crate) struct Plugins(Mutex<IndexMap<String, Arc<Plugin>>>);

impl Plugins {
    pub fn state(&self) -> Vec<LinesPlugin> {
        lock(&self.0).values().map(|plugin| plugin.view()).collect()
    }

    /// The plugin and the channel that `<module>/<channel>` names.
    fn channel(&self, key: &str) -> Option<(Arc<Plugin>, String)> {
        let mut parts = key.split('/');
        let (module, channel) = (parts.next()?, parts.next()?);
        let plugin = lock(&self.0).get(module).cloned()?;
        let known = plugin.daemon.channels.iter().any(|c| c.id == channel);
        known.then(|| (plugin, channel.to_owned()))
    }

    /// The name of a channel for people.
    pub fn title(&self, key: &str) -> String {
        let title = self.channel(key).and_then(|(plugin, id)| {
            let channel = plugin.daemon.channels.iter().find(|c| c.id == id)?;
            Some(channel.title.clone())
        });
        title.unwrap_or_else(|| key.to_owned())
    }

    pub fn send(&self, key: &str, text: String, markdown: String) {
        if let Some((plugin, channel)) = self.channel(key) {
            plugin.write(Outgoing::Send {
                channel,
                text,
                markdown,
            });
        }
    }

    /// The service's own reaction, for a message whose plugin said that it can carry one.
    pub fn react(&self, key: &str, react_to: String, emoji: String) {
        if let Some((plugin, channel)) = self.channel(key) {
            plugin.write(Outgoing::React {
                channel,
                react_to,
                emoji,
            });
        }
    }

    pub async fn stop(&self) {
        let plugins: Vec<_> = lock(&self.0).values().cloned().collect();
        for plugin in &plugins {
            plugin.abort.cancel();
        }
        for plugin in plugins {
            plugin.jobs.settled().await;
        }
    }
}

impl LinesRuntime {
    /// Starts the plugins of trusted modules, and ends those whose module is off, gone or changed.
    pub(crate) async fn sync_plugins(self: &Arc<Self>) -> Result<()> {
        let modules = self.options.modules.refresh().await?;
        let running: Vec<_> = lock(&self.plugins.0).values().cloned().collect();
        for plugin in running {
            let current = modules.iter().find(|module| module.name == plugin.module);
            if current.is_some_and(|m| m.enabled && m.revision == plugin.revision) {
                continue;
            }
            plugin.abort.cancel();
            plugin.jobs.settled().await;
            lock(&self.plugins.0).shift_remove(&plugin.module);
        }
        for module in modules {
            let LinesModule {
                name,
                revision,
                enabled: true,
                trusted: true,
                daemon: Some(daemon),
            } = module
            else {
                continue;
            };
            let (write, messages) = mpsc::unbounded_channel();
            let plugin = Arc::new(Plugin {
                module: name.clone(),
                revision,
                daemon,
                status: Mutex::new(LinesPluginStatus::Stopped),
                write,
                abort: Abort::new(),
                jobs: Jobs::new(),
            });
            {
                let mut plugins = lock(&self.plugins.0);
                if self.stopping() || plugins.contains_key(&name) {
                    continue;
                }
                plugins.insert(name, plugin.clone());
            }
            let work = supervise(self.clone(), plugin.clone(), messages);
            plugin.jobs.start("lines.plugin", Box::pin(work));
        }
        self.changed();
        Ok(())
    }

    /// Takes a message or an event of a plugin. What it did not declare is dropped.
    pub(crate) fn accept(self: &Arc<Self>, plugin: &Plugin, incoming: Incoming) -> Result<()> {
        let module = &plugin.module;
        match incoming {
            Incoming::Inbound {
                channel,
                text,
                react_to,
            } => {
                if !plugin.daemon.channels.iter().any(|c| c.id == channel) {
                    return Ok(());
                }
                let channel = format!("{module}/{channel}");
                let bound = self.lines().into_iter().find(|line| {
                    let line = &lock(&line.book).line;
                    line.channels.contains(&channel)
                });
                let line = match bound {
                    Some(line) => line,
                    None => self.first()?,
                };
                let origin = LinesMessageOrigin {
                    device: LinesDevice::Plugin,
                    input: LinesInput::Text,
                    voice_share: None,
                    channel: Some(channel),
                    react_to: react_to.filter(|id| !id.is_empty()),
                };
                let run = RunCommand {
                    prompt: text,
                    ..RunCommand::default()
                };
                line.background(line.person(run, origin, None));
            }
            Incoming::Event { event, data } => {
                if !plugin.daemon.events.iter().any(|e| e.id == event) {
                    return Ok(());
                }
                let key = format!("{module}/{event}");
                let rows = data.iter().map(|(name, value)| match value {
                    Value::String(text) => format!("- {name}: {text}"),
                    value => format!("- {name}: {}", yaml::flow(value)),
                });
                let body = rows.collect::<Vec<_>>().join("\n");
                let name = format!("plugin:{key}");
                let lines = self.lines();
                for line in &lines {
                    line.start_watches_for(&name, &body);
                }
                if !lines.iter().any(|line| line.waits_for(&name)) {
                    let id = hash::uuid();
                    let kind = LinesJournalKind::Plugin;
                    let first = self.first()?;
                    first.background(first.event(Wake::new(
                        kind,
                        key,
                        LinesTrust::Relay,
                        id,
                        body,
                    )));
                }
            }
        }
        Ok(())
    }
}
