//! The process that runs the services of one module.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use fl_base::js::{self, HelperProcess};
use fl_base::{Error, Result, codes};
use fl_ports::Services;

use super::MODULE_FAILED;
use super::link::Link;

/// How long the cleanup of a module may take.
const CLEANUP: Duration = Duration::from_secs(30);

pub(super) struct HostProcess {
    pub link: Arc<Link>,
    process: HelperProcess,
}

impl HostProcess {
    /// Starts the helper in the folder of the project.
    pub fn start(owner: &str, workspace: &Path, services: Arc<dyn Services>) -> Result<Self> {
        let command = js::platform_host_command()?;
        let stopped = format!("The services of module {owner} stopped");
        let process = HelperProcess::start(command, workspace, MODULE_FAILED, stopped)?;
        let link = Link::new(owner.to_owned(), services, Arc::clone(&process.peer));
        Ok(Self { link, process })
    }

    /// Lets the module clean up and waits for the end of the process.
    pub async fn close(&self) -> Result<()> {
        self.process.close(CLEANUP).await.map_err(|error| {
            if error.code != codes::TIMEOUT {
                return error;
            }
            let text = format!("Module {} did not clean up in time", self.link.owner);
            Error::new(MODULE_FAILED, text)
        })
    }
}
