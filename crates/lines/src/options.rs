//! What the runtime of Lines works with.

use std::path::PathBuf;
use std::sync::Arc;

use fl_atlas::Atlas;
use fl_base::{BoxFuture, Result};
use fl_config::HarnessConfig;
use fl_ports::{
    DaemonLink, LinesModules, ModelBinder, RegistryMaker, SessionLogs, SessionOpener,
    SessionOptions, SessionPool,
};
use fl_proto_services::lines::{LinesDevice, LinesPresenceState, LinesSettings};
use serde_json::Value;

use crate::approval_risk::StaysInside;

/// Gives the settings as they are now.
pub type ReadConfig = Arc<dyn Fn() -> Arc<HarnessConfig> + Send + Sync>;

/// The keys that the settings hold.
pub type SecretsOf = Arc<dyn Fn(&HarnessConfig) -> Vec<String> + Send + Sync>;

/// Gives the options of an ordinary chat with this session id.
pub type OptionsFor = Arc<dyn Fn(&str) -> SessionOptions + Send + Sync>;

/// Writes the settings of Lines into the settings of the profile.
pub type SaveSettings = Arc<dyn Fn(LinesSettings) -> BoxFuture<'static, Result<()>> + Send + Sync>;

/// Notifies the person: id and name of the line, the text, and whether it asks for an approval.
pub type Notify = Arc<dyn Fn(&str, &str, &str, bool) + Send + Sync>;

/// What the runtime of Lines gets from the app.
#[derive(Clone)]
pub struct Options {
    /// The home of Lines, `<profile>/lines`.
    pub cwd: PathBuf,
    pub atlas: Arc<Atlas>,
    pub pool: Arc<dyn SessionPool>,
    pub logs: Arc<dyn SessionLogs>,
    /// The settings as they are now.
    pub config: ReadConfig,
    /// Finds the keys to keep out of the log.
    pub secrets: SecretsOf,
    pub session_options: OptionsFor,
    /// Saves the settings of Lines.
    pub change: SaveSettings,
    pub daemon: Arc<dyn DaemonLink>,
    pub sessions: Arc<dyn SessionOpener>,
    pub registry: RegistryMaker,
    pub models: Arc<dyn ModelBinder>,
    pub modules: Arc<dyn LinesModules>,
    pub stays_inside: StaysInside,
    /// Gets the whole state after a change, at most every 300 ms.
    pub emit: Arc<dyn Fn(Value) + Send + Sync>,
    pub push: Notify,
}

/// Where the person is, read at one moment.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Here {
    pub device: Option<LinesDevice>,
    pub state: LinesPresenceState,
    pub quiet: bool,
    pub last_writer: Option<LinesDevice>,
}

impl Here {
    pub fn resting(self) -> bool {
        self.quiet || self.state == LinesPresenceState::Away
    }
}
