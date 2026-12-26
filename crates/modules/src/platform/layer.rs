//! The services of one loaded module.

use std::collections::BTreeMap;
use std::sync::Arc;

use fl_base::{BoxFuture, Error, Result};
use fl_ports::{OnDrop, ServiceLayer, ServiceRegistration, codes};
use fl_proto::modules::ModuleServiceMode;
use serde::Deserialize;

use super::link::Link;
use super::process::HostProcess;
use super::remote::RemoteService;
use crate::lease::Leases;
use crate::package::ModuleFiles;

/// Told of the errors that services have outside of a call, by module.
pub(crate) type PlatformReport = Arc<dyn Fn(&str, &Error) + Send + Sync>;

/// One line of the list that a module gives after its setup.
#[derive(Debug, Clone, Deserialize)]
pub(super) struct Offered {
    pub service: String,
    pub signature: String,
    pub mode: ModuleServiceMode,
}

/// What a module offers and needs.
#[derive(Debug, Clone, Default, Deserialize)]
pub(super) struct Opened {
    pub registrations: Vec<Offered>,
    pub requirements: BTreeMap<String, String>,
}

/// The services of a module. Calls keep it loaded: unloading waits for the last of them.
#[derive(Clone)]
pub(crate) struct PlatformLayer {
    opened: Arc<Opened>,
    link: Arc<Link>,
    leases: Leases,
}

impl PlatformLayer {
    /// `files` is the copy of the module, which goes after its process.
    pub(super) fn new(
        opened: Opened,
        process: HostProcess,
        files: ModuleFiles,
        report: PlatformReport,
    ) -> Self {
        let link = Arc::clone(&process.link);
        let unload = move || -> BoxFuture<'static, ()> {
            Box::pin(async move {
                if let Err(error) = process.close().await {
                    report(&process.link.owner, &error);
                }
                drop(files);
            })
        };
        Self {
            opened: Arc::new(opened),
            link,
            leases: Leases::new(Box::new(unload)),
        }
    }

    pub(super) fn link(&self) -> &Arc<Link> {
        &self.link
    }

    /// Whether the process of the services runs. One that ended by itself is opened again.
    pub fn is_alive(&self) -> bool {
        !self.link.ended.is_aborted()
    }

    /// Refuses new calls and unloads the module once nothing uses it. Resolves at once while
    /// something does.
    pub fn retire(&self) -> BoxFuture<'static, ()> {
        self.leases.retire()
    }
}

impl ServiceLayer for PlatformLayer {
    fn owner(&self) -> &str {
        &self.link.owner
    }

    fn registrations(&self) -> Vec<ServiceRegistration> {
        let offered = self.opened.registrations.iter().enumerate();
        offered
            .map(|(index, offered)| ServiceRegistration {
                id: offered.service.clone(),
                signature: offered.signature.clone(),
                mode: offered.mode,
                handler: Arc::new(RemoteService {
                    layer: self.clone(),
                    index,
                }),
            })
            .collect()
    }

    fn requirements(&self) -> BTreeMap<String, String> {
        self.opened.requirements.clone()
    }

    fn acquire(&self, pinned: bool) -> Result<OnDrop> {
        self.leases.acquire(pinned).ok_or_else(|| {
            let text = format!("Service owner {} was unloaded", self.owner());
            Error::new(codes::SERVICE, text)
        })
    }
}
