//! What the person did in the window, as it reports it. Kept in memory only.

use fl_proto::check::{count, join, len, number, opt_len};
use fl_proto::{Issue, Validate, parsed, str_enum};
use serde::{Deserialize, Serialize};

use crate::lines::LinesDevice;

str_enum!(LinesActionKind { Press = "press", Open = "open", Error = "error", Run = "run" });

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinesAction {
    /// Epoch ms on the device's clock; the batch carries its `now` to correct the skew.
    #[serde(serialize_with = "number")]
    pub at: f64,
    pub kind: LinesActionKind,
    pub screen: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// Accessible name, what was opened, the error text or the run's outcome.
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disabled: Option<bool>,
    /// For errors: where it happened.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinesActionBatch {
    pub device: LinesDevice,
    #[serde(serialize_with = "number")]
    pub now: f64,
    pub actions: Vec<LinesAction>,
}

impl Validate for LinesAction {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.screen, 0, 80, path, "screen")?;
        opt_len(&self.region, 0, 80, path, "region")?;
        opt_len(&self.role, 0, 40, path, "role")?;
        len(&self.name, 0, 300, path, "name")?;
        opt_len(&self.state, 0, 80, path, "state")
    }
}

impl Validate for LinesActionBatch {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        count(self.actions.len(), 0, 200, path, "actions")?;
        self.actions.validate(&join(path, "actions"))
    }
}

parsed!(LinesAction, LinesActionBatch);
