//! Where a module's interface goes and what it may reach.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::check::{len, range, strings};
use crate::{Issue, Validate, parsed, str_enum};

pub const MODULE_SURFACE_BYTES: usize = 8 * 1024 * 1024;

str_enum!(PlacementPosition {
    Replace = "replace", Before = "before", After = "after", Prepend = "prepend", Append = "append",
});

/// A CSS selector and a DOM insertion position.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModulePlacement {
    pub selector: String,
    pub position: PlacementPosition,
    #[serde(default)]
    pub order: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ModuleHarnessAccess {
    pub commands: Vec<String>,
    pub state: bool,
    pub events: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModuleInterface {
    pub module: String,
    pub revision: String,
    pub styles: u64,
    pub surfaces: Vec<String>,
}

/// A command a module frame sends: `type` plus any other fields.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ModuleHostCommand(pub Map<String, Value>);

impl ModuleHostCommand {
    /// The command name.
    pub fn kind(&self) -> &str {
        self.0
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default()
    }
}

impl Validate for ModulePlacement {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.selector, 1, 512, path, "selector")?;
        range(self.order as f64, -1000.0, 1000.0, path, "order")
    }
}

impl Validate for ModuleHarnessAccess {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        strings(&self.commands, 128, 1, 100, path, "commands")
    }
}

impl Validate for ModuleHostCommand {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(self.kind(), 1, 100, path, "type")
    }
}

parsed!(ModulePlacement, ModuleHarnessAccess, ModuleHostCommand);
