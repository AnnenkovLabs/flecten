//! What tools that run Flecten need from subsystems that stand above them.

use std::path::Path;

use fl_base::json::JsonObject;
use fl_base::{Abort, BoxFuture, Result};

/// Folders that hold a module.
pub trait ModuleFolders: Send + Sync {
    /// Checks the folder and gives the name its manifest declares.
    fn module_name(&self, folder: &Path) -> BoxFuture<'static, Result<String>>;
}

/// What the background service of the profile answered to a command for Lines.
#[derive(Debug, Clone, PartialEq)]
pub enum DaemonLines {
    /// No service runs for this profile.
    NoService,
    /// It runs, without a Lines home.
    NoHome,
    /// The response as it came, with `ok`.
    Answer(JsonObject),
}

/// Where the Lines of the profile run.
pub trait LinesHome: Send + Sync {
    /// Sends a command with its `type` to the Lines home beside this project.
    fn at_daemon(
        &self,
        command: JsonObject,
        signal: Abort,
    ) -> BoxFuture<'static, Result<DaemonLines>>;

    /// Sends it to the Lines home of the linked server.
    fn at_server(&self, command: JsonObject) -> BoxFuture<'static, Result<JsonObject>>;
}
