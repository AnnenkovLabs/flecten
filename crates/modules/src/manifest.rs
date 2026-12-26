//! The manifest of a module, `.flecten-module/module.json`.

use std::collections::HashSet;

use fl_base::{Error, Result};
use fl_config::{McpServerConfig, parse_mcp_server_config};
use fl_ports::DaemonEndpoint;
use fl_proto::check::{count, ensure, join, len, strings};
use fl_proto::hooks::HooksConfig;
use fl_proto::module_interface::{ModuleHarnessAccess, ModulePlacement};
use fl_proto::module_marketplace::PlatformScope;
use fl_proto::modules::module_id;
use fl_proto::{Issue, Validate};
use indexmap::IndexMap;
use serde::Deserialize;
use serde_json::Value;

/// Id of the server that runs `runtime.entry`.
pub const RUNTIME_SERVER: &str = "runtime";

/// A checked manifest.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ModuleManifest {
    pub schema_version: u64,
    pub name: String,
    pub version: String,
    pub description: String,
    #[serde(default)]
    pub capabilities: Vec<String>,
    #[serde(default)]
    pub requires: Vec<String>,
    #[serde(default)]
    pub conflicts: Vec<String>,
    #[serde(default)]
    pub instructions: Vec<String>,
    #[serde(default)]
    pub styles: Vec<String>,
    #[serde(default)]
    pub resources: Vec<ManifestResource>,
    /// A long-running process for Lines: channels and events over JSON lines on stdio.
    pub daemon: Option<ManifestDaemon>,
    pub runtime: Option<ManifestRuntime>,
    pub platform: Option<ManifestPlatform>,
    #[serde(default)]
    pub mcp: ManifestMcp,
    #[serde(default)]
    pub hooks: HooksConfig,
    #[serde(default)]
    pub surfaces: Vec<ManifestSurface>,
}

/// A guide the model can read.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManifestResource {
    pub id: String,
    pub path: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManifestDaemon {
    pub entry: String,
    #[serde(default)]
    pub channels: Vec<ManifestEndpoint>,
    #[serde(default)]
    pub events: Vec<ManifestEndpoint>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManifestEndpoint {
    pub id: String,
    pub title: String,
}

/// A server on the module SDK.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ManifestRuntime {
    pub entry: String,
    /// Tools that change nothing, by the names the model sees.
    pub read_only_tools: Option<Vec<String>>,
}

/// Services that replace or wrap steps of the harness.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManifestPlatform {
    pub entry: String,
    #[serde(default = "session")]
    pub scope: PlatformScope,
}

fn session() -> PlatformScope {
    PlatformScope::Session
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct ManifestMcp {
    #[serde(default)]
    pub servers: IndexMap<String, ManifestServer>,
}

/// A server definition, checked like one of the settings.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(try_from = "Value")]
pub struct ManifestServer(pub McpServerConfig);

impl TryFrom<Value> for ManifestServer {
    type Error = Error;

    fn try_from(value: Value) -> Result<Self> {
        parse_mcp_server_config(value).map(Self)
    }
}

/// A page of the module in the window.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManifestSurface {
    pub id: String,
    pub title: String,
    pub entry: String,
    #[serde(default)]
    pub tools: Vec<String>,
    #[serde(default)]
    pub resources: Vec<String>,
    pub placement: Option<ModulePlacement>,
    #[serde(default)]
    pub harness: ModuleHarnessAccess,
}

impl ModuleManifest {
    /// Reads and checks a manifest.
    pub fn parse(value: Value) -> Result<Self> {
        let mut manifest: Self = fl_base::json::read(value)?;
        manifest.validate("")?;
        Ok(manifest)
    }

    /// Every file that the manifest names.
    pub(crate) fn files(&self) -> impl Iterator<Item = &str> {
        let entries = [
            self.runtime.as_ref().map(|runtime| &runtime.entry),
            self.platform.as_ref().map(|platform| &platform.entry),
            self.daemon.as_ref().map(|daemon| &daemon.entry),
        ];
        self.instructions
            .iter()
            .chain(&self.styles)
            .chain(self.resources.iter().map(|resource| &resource.path))
            .chain(self.surfaces.iter().map(|surface| &surface.entry))
            .chain(entries.into_iter().flatten())
            .map(String::as_str)
    }

    /// The servers of the manifest and the one of the module SDK.
    pub fn server_count(&self) -> usize {
        self.mcp.servers.len() + usize::from(self.runtime.is_some())
    }

    fn names(&self) -> [(&'static str, &Vec<String>); 2] {
        [("requires", &self.requires), ("conflicts", &self.conflicts)]
    }
}

impl Validate for ModuleManifest {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        ensure(
            self.schema_version == 1,
            path,
            "schemaVersion",
            "Expected 1",
        )?;
        module_id(&self.name, path, "name")?;
        len(&self.version, 1, 80, path, "version")?;
        len(&self.description, 1, 2000, path, "description")?;
        strings(&self.capabilities, 32, 1, 128, path, "capabilities")?;
        for (key, names) in self.names() {
            count(names.len(), 0, 16, path, key)?;
            names
                .iter()
                .try_for_each(|name| module_id(name, path, key))?;
        }
        for (key, paths, max) in [
            ("instructions", &self.instructions, 32),
            ("styles", &self.styles, 16),
        ] {
            count(paths.len(), 0, max, path, key)?;
            paths.iter().try_for_each(|file| inside(file, path, key))?;
        }
        count(self.resources.len(), 0, 256, path, "resources")?;
        self.resources.validate(&join(path, "resources"))?;
        unique(
            self.resources.iter().map(|item| &item.id),
            path,
            "resources",
        )?;
        if let Some(daemon) = &mut self.daemon {
            daemon.validate(&join(path, "daemon"))?;
        }
        if let Some(runtime) = &self.runtime {
            let at = join(path, "runtime");
            inside(&runtime.entry, &at, "entry")?;
            let tools = runtime.read_only_tools.as_deref().unwrap_or_default();
            strings(tools, 128, 1, 256, &at, "readOnlyTools")?;
            let free = !self.mcp.servers.contains_key(RUNTIME_SERVER);
            let reserved = "The runtime server id is reserved for the module SDK";
            ensure(free, path, "runtime", reserved)?;
        }
        if let Some(platform) = &self.platform {
            inside(&platform.entry, &join(path, "platform"), "entry")?;
        }
        ensure(
            self.mcp.servers.len() <= 16,
            path,
            "mcp",
            "At most 16 servers",
        )?;
        let mut ids = self.mcp.servers.keys();
        ids.try_for_each(|id| module_id(id, &join(path, "mcp.servers"), id))?;
        self.hooks.validate(&join(path, "hooks"))?;
        count(self.surfaces.len(), 0, 16, path, "surfaces")?;
        self.surfaces.validate(&join(path, "surfaces"))?;
        unique(self.surfaces.iter().map(|item| &item.id), path, "surfaces")
    }
}

impl Validate for ManifestResource {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.id, 1, 128, path, "id")?;
        inside(&self.path, path, "path")?;
        len(&self.description, 1, 1000, path, "description")
    }
}

impl Validate for ManifestDaemon {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        inside(&self.entry, path, "entry")?;
        for (key, endpoints) in [("channels", &self.channels), ("events", &self.events)] {
            for endpoint in endpoints {
                module_id(&endpoint.id, path, key)?;
                len(&endpoint.title, 1, usize::MAX, path, key)?;
            }
        }
        Ok(())
    }
}

impl Validate for ManifestSurface {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        module_id(&self.id, path, "id")?;
        len(&self.title, 1, 100, path, "title")?;
        inside(&self.entry, path, "entry")?;
        strings(&self.tools, 128, 1, 256, path, "tools")?;
        strings(&self.resources, 256, 1, 128, path, "resources")?;
        self.placement.validate(&join(path, "placement"))?;
        self.harness.validate(&join(path, "harness"))
    }
}

impl From<&ManifestEndpoint> for DaemonEndpoint {
    fn from(endpoint: &ManifestEndpoint) -> Self {
        Self {
            id: endpoint.id.clone(),
            title: endpoint.title.clone(),
        }
    }
}

/// A relative path with `/` that stays inside the module.
pub(crate) fn inside(file: &str, path: &str, key: &str) -> Result<(), Issue> {
    len(file, 1, 1024, path, key)?;
    let ok = !file.contains('\\') && file.split('/').all(|part| !matches!(part, "" | "." | ".."));
    ensure(ok, path, key, "Use a relative path inside the module")
}

fn unique<'a>(ids: impl Iterator<Item = &'a String>, path: &str, key: &str) -> Result<(), Issue> {
    let mut seen = HashSet::new();
    let ok = ids.into_iter().all(|id| seen.insert(id));
    ensure(ok, path, key, "Duplicate id")
}
