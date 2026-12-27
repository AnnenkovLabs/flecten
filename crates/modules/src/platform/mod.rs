//! Services of modules, which run in a JavaScript process of their own.

mod calls;
mod event;
mod layer;
mod link;
mod process;
mod remote;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use fl_base::{Abort, Error, Result, abortable};
use fl_ports::Services;
use serde_json::json;

pub(crate) use layer::{PlatformLayer, PlatformReport};
pub use link::MODULE_FAILED;

use crate::package::{ModuleFiles, ModulePackage};
use layer::Opened;
use process::HostProcess;

/// How long the setup of a module may take. A project waits for it before it opens.
const SETUP: Duration = Duration::from_secs(30);

/// Where the services of a module run and what they reach.
pub(crate) struct PlatformInput<'a> {
    pub module: &'a ModulePackage,
    pub files: ModuleFiles,
    pub workspace: &'a Path,
    pub session_id: Option<&'a str>,
    /// Services for calls of the module outside of a call to it.
    pub services: Arc<dyn Services>,
    pub report: PlatformReport,
}

/// Runs the setup of `platform.entry`. A setup that fails cleans up what it had started.
pub(crate) async fn open_platform(
    input: PlatformInput<'_>,
    signal: &Abort,
) -> Result<PlatformLayer> {
    let manifest = &input.module.manifest;
    let missing = || Error::internal("The module has no platform services");
    let platform = manifest.platform.as_ref().ok_or_else(missing)?;
    signal.check()?;
    let process = HostProcess::start(&manifest.name, input.workspace, input.services)?;
    let mut params = json!({
        "apiVersion": 1,
        "module": manifest.name,
        "entry": input.files.root().join(&platform.entry),
        "workspace": input.workspace,
        "moduleRoot": input.files.root(),
    });
    if let Some(session_id) = input.session_id {
        params["sessionId"] = session_id.into();
    }
    let link = &process.link;
    let text = format!(
        "The setup of module {} did not finish in {} seconds",
        manifest.name,
        SETUP.as_secs()
    );
    let limit = signal.with_timeout_reason(SETUP, Error::new(MODULE_FAILED, text));
    let answer = abortable(link.ask(link.next_id(), "open", params), &limit).await;
    let opened = answer.and_then(|mut answer| {
        let value = answer.get_mut("value").map(serde_json::Value::take);
        fl_base::json::from_value::<Opened>(value.unwrap_or_default())
            .map_err(|error| Error::internal(format!("The module host answered wrongly: {error}")))
    });
    let failed = opened.as_ref().err().cloned();
    let layer = PlatformLayer::new(
        opened.unwrap_or_default(),
        process,
        input.files,
        input.report,
    );
    match failed {
        Some(error) => {
            layer.retire().await;
            Err(error)
        }
        None => Ok(layer),
    }
}
