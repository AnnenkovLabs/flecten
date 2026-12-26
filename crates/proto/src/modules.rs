//! Installed modules as the window sees and changes them.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::check::{count, ensure, join, len, opt_len};
use crate::module_interface::{
    ModuleHarnessAccess, ModuleHostCommand, ModuleInterface, ModulePlacement,
};
use crate::module_marketplace::PlatformScope;
use crate::{Issue, Validate, parsed, str_enum};

/// Lowercase letters, digits and hyphens, at most 80.
pub fn module_id(text: &str, path: &str, key: &str) -> Result<(), Issue> {
    len(text, 1, 80, path, key)?;
    let ok = text
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    ensure(ok, path, key, "Use lowercase letters, digits and hyphens")
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ModuleReference {
    pub name: String,
    pub revision: String,
    pub requested: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_revision: Option<String>,
}

/// Checks the modules active in a session, at most 32.
pub fn check_module_references(
    references: &mut Vec<ModuleReference>,
    path: &str,
) -> Result<(), Issue> {
    count(references.len(), 0, 32, path, "")?;
    references.validate(path)
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ModuleContributions {
    pub instructions: u64,
    pub resources: u64,
    pub servers: u64,
    pub hooks: u64,
    pub surfaces: u64,
    #[serde(default)]
    pub styles: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModuleView {
    pub name: String,
    pub version: String,
    pub description: String,
    pub capabilities: Vec<String>,
    pub path: String,
    pub revision: String,
    pub trusted: bool,
    pub enabled: bool,
    pub development: bool,
    #[serde(default)]
    pub interface_enabled: bool,
    pub requires: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub platform_scope: Option<PlatformScope>,
    pub contributions: ModuleContributions,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModuleSurface {
    pub module: String,
    pub id: String,
    pub title: String,
    pub revision: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub placement: Option<ModulePlacement>,
    #[serde(default)]
    pub harness: ModuleHarnessAccess,
}

str_enum!(ModuleServiceMode { Provide = "provide", Replace = "replace", Wrap = "wrap" });

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModuleServiceView {
    pub owner: String,
    pub service: String,
    pub mode: ModuleServiceMode,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModuleError {
    pub path: String,
    pub message: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ModuleState {
    pub revision: u64,
    pub modules: Vec<ModuleView>,
    pub active: Vec<ModuleReference>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub services: Option<Vec<ModuleServiceView>>,
    pub errors: Vec<ModuleError>,
    pub surfaces: Vec<ModuleSurface>,
    #[serde(default)]
    pub interfaces: Vec<ModuleInterface>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "lowercase")]
pub enum ModuleChange {
    Install {
        path: String,
    },
    Trust {
        path: String,
        revision: String,
    },
    Enable {
        path: String,
        enabled: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        revision: Option<String>,
    },
    Development {
        path: String,
        enabled: bool,
    },
    Remove {
        path: String,
    },
    Interface {
        path: String,
        enabled: bool,
    },
}

str_enum!(ModuleFrameMethod {
    Tools = "tools", Call = "call", Read = "read", Snapshot = "snapshot", Subscribe = "subscribe",
    Request = "request",
});
str_enum!(ModuleFrameTag { Request = "flecten.module.request" });

/// A message from a module's sandboxed frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModuleFrameRequest {
    #[serde(rename = "type")]
    pub kind: ModuleFrameTag,
    pub id: String,
    pub method: ModuleFrameMethod,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<ModuleHostCommand>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arguments: Option<Map<String, Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resource: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<u64>,
}

impl Validate for ModuleReference {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        module_id(&self.name, path, "name")?;
        len(&self.revision, 1, 128, path, "revision")?;
        opt_len(&self.context_revision, 0, 128, path, "contextRevision")
    }
}

impl Validate for ModuleView {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        module_id(&self.name, path, "name")
    }
}

impl Validate for ModuleSurface {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        module_id(&self.module, path, "module")?;
        module_id(&self.id, path, "id")?;
        self.placement.validate(&join(path, "placement"))?;
        self.harness.validate(&join(path, "harness"))
    }
}

impl Validate for ModuleState {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        self.modules.validate(&join(path, "modules"))?;
        check_module_references(&mut self.active, &join(path, "active"))?;
        self.surfaces.validate(&join(path, "surfaces"))
    }
}

impl Validate for ModuleChange {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        let (ModuleChange::Install { path: target }
        | ModuleChange::Trust { path: target, .. }
        | ModuleChange::Enable { path: target, .. }
        | ModuleChange::Development { path: target, .. }
        | ModuleChange::Remove { path: target }
        | ModuleChange::Interface { path: target, .. }) = self;
        len(target, 1, usize::MAX, path, "path")?;
        match self {
            ModuleChange::Trust { revision, .. } => len(revision, 1, usize::MAX, path, "revision"),
            ModuleChange::Enable { revision, .. } => {
                opt_len(revision, 1, usize::MAX, path, "revision")
            }
            _ => Ok(()),
        }
    }
}

impl Validate for ModuleFrameRequest {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.id, 1, 100, path, "id")?;
        self.command.validate(&join(path, "command"))?;
        opt_len(&self.tool, 1, 256, path, "tool")?;
        opt_len(&self.resource, 1, 256, path, "resource")
    }
}

parsed!(
    ModuleReference,
    ModuleView,
    ModuleSurface,
    ModuleState,
    ModuleChange,
    ModuleFrameRequest
);
