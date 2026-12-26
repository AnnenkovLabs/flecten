//! What the runtime of Lines takes from the crates above it.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use fl_base::{Abort, BoxFuture, Result};
use fl_config::HarnessConfig;
use serde_json::Value;

use crate::{
    ModelProvider, SessionHandle, SessionOptions, TimedEvent, Tool, ToolContext, ToolLimits,
    ToolRegistry,
};

/// The daemon of this profile, reached through its HTTP interface.
pub trait DaemonLink: Send + Sync {
    /// Whether the profile has the record of a daemon. It is read afresh, as a daemon that starts
    /// again has another address.
    fn known(&self) -> bool;

    /// Sends a request and gives the JSON of the answer. A refusal keeps the code of the daemon,
    /// such as `not_found`. Without a record it fails with "The daemon is not running."
    fn call(
        &self,
        method: &'static str,
        path: String,
        body: Option<Value>,
        signal: Abort,
    ) -> BoxFuture<'static, Result<Value>>;

    /// How long a command may take; `otherwise` for one without a time of its own.
    fn command_timeout(&self, kind: &str, otherwise: Duration) -> Duration;
}

/// Makes the session of a chat from complete options, with the events it starts from.
pub trait SessionOpener: Send + Sync {
    fn open(
        &self,
        options: SessionOptions,
        events: Vec<TimedEvent>,
    ) -> BoxFuture<'static, Result<Arc<dyn SessionHandle>>>;
}

/// Why a tool may not be used; `None` allows it.
pub type AuthorizeTool = Arc<dyn Fn(&str, &ToolContext) -> Option<String> + Send + Sync>;

/// Makes a registry in which every tool is ready from the start.
pub type RegistryMaker = Arc<
    dyn Fn(Vec<Arc<dyn Tool>>, ToolLimits, AuthorizeTool) -> Arc<dyn ToolRegistry> + Send + Sync,
>;

/// Turns the model that some settings select into what a session or a request needs.
pub trait ModelBinder: Send + Sync {
    /// The provider of the selected model. One that is not set up fails at its first request.
    fn provider(&self, config: &HarnessConfig) -> Arc<dyn ModelProvider>;

    /// Changes everything in `options` that depends on the model: provider, limits, reasoning,
    /// variant, prices, modalities and vision.
    fn apply(&self, config: &HarnessConfig, options: &mut SessionOptions);
}

/// A channel or an event that the process of a module offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DaemonEndpoint {
    pub id: String,
    pub title: String,
}

/// The process of a module that talks with Lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleDaemon {
    /// Script inside the module.
    pub entry: String,
    pub channels: Vec<DaemonEndpoint>,
    pub events: Vec<DaemonEndpoint>,
}

/// A module of the workspace as Lines sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinesModule {
    pub name: String,
    /// Changes with every change of its files.
    pub revision: String,
    pub enabled: bool,
    pub trusted: bool,
    pub daemon: Option<ModuleDaemon>,
}

/// A private copy of a module for one process.
pub trait ModuleCopy: Send + Sync {
    fn root(&self) -> &Path;

    /// Deletes the copy.
    fn close(&self) -> BoxFuture<'static, Result<()>>;
}

/// The modules whose processes Lines runs.
pub trait LinesModules: Send + Sync {
    /// Reads the modules again when their folders changed and gives all of them.
    fn refresh(&self) -> BoxFuture<'static, Result<Vec<LinesModule>>>;

    /// Copies a module of the last refresh below `cwd`. Fails when that revision is gone.
    fn copy(
        &self,
        name: &str,
        revision: &str,
        cwd: PathBuf,
    ) -> BoxFuture<'static, Result<Box<dyn ModuleCopy>>>;
}
