//! What the running browsers hold, and what brings them up to date.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use fl_base::{BoxFuture, Result};
use fl_proto_services::browser_extensions::{BrowserExtension, BrowserMode};
use serde::{Deserialize, Serialize};

use crate::records::ExtensionRecord;

/// One Chrome build of an installed extension, under the extension's own id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Loadable {
    pub id: String,
    pub name: String,
    pub path: String,
}

/// The running Chromes. Neither call may start a browser: with none running there is nothing to do.
pub trait Chrome: Send + Sync {
    /// Unloads the extension everywhere, and loads it anew when one is given.
    fn set(&self, id: String, load: Option<Loadable>) -> BoxFuture<'static, Result<()>>;
    /// The id a running Chrome gave the extension.
    fn runtime_id(&self, id: String) -> BoxFuture<'static, Option<String>>;
}

/// For a runtime without a Chrome.
pub struct NoChrome;

impl Chrome for NoChrome {
    fn set(&self, _: String, _: Option<Loadable>) -> BoxFuture<'static, Result<()>> {
        Box::pin(async { Ok(()) })
    }

    fn runtime_id(&self, _: String) -> BoxFuture<'static, Option<String>> {
        Box::pin(async { None })
    }
}

pub(crate) fn loadable(record: &ExtensionRecord) -> Option<Loadable> {
    let build = record
        .build(BrowserMode::Devtools)
        .filter(|_| record.enabled)?;
    Some(Loadable {
        id: record.id.clone(),
        name: record.name.clone(),
        path: build.path.clone(),
    })
}

fn stamp(record: &ExtensionRecord) -> Option<&str> {
    let build = record
        .build(BrowserMode::Browse)
        .filter(|_| record.enabled)?;
    Some(&build.stamp)
}

type Listener = Weak<dyn Fn() + Send + Sync>;

pub(crate) struct Running {
    pub chrome: Arc<dyn Chrome>,
    /// What the running Camoufox was started with; absent while none runs.
    firefox: Mutex<Option<HashMap<String, String>>>,
    restart: Mutex<Vec<Listener>>,
}

impl Running {
    pub(crate) fn new(chrome: Arc<dyn Chrome>) -> Self {
        Self {
            chrome,
            firefox: Default::default(),
            restart: Default::default(),
        }
    }

    /// Whether the running Camoufox has another version of the record than is stored.
    fn outdated(&self, record: &ExtensionRecord) -> bool {
        let firefox = self.firefox.lock().unwrap_or_else(PoisonError::into_inner);
        firefox
            .as_ref()
            .is_some_and(|loaded| loaded.get(&record.id).map(String::as_str) != stamp(record))
    }

    pub(crate) fn view(&self, record: &ExtensionRecord) -> BrowserExtension {
        let pending = self.outdated(record);
        BrowserExtension {
            id: record.id.clone(),
            name: record.name.clone(),
            description: record.description.clone(),
            enabled: record.enabled,
            builds: record
                .builds
                .iter()
                .map(|build| build.shown(pending && build.mode == BrowserMode::Browse))
                .collect(),
            icon: record.icon.clone(),
        }
    }

    /// Chrome changes live; a changed add-on needs Camoufox to start again.
    pub(crate) async fn apply(&self, record: &ExtensionRecord) -> Result<()> {
        self.chrome.set(record.id.clone(), loadable(record)).await?;
        if self.outdated(record) {
            let listeners: Vec<_> = {
                let mut list = self.restart.lock().unwrap_or_else(PoisonError::into_inner);
                list.retain(|listener| listener.strong_count() > 0);
                list.iter().filter_map(Weak::upgrade).collect()
            };
            for listener in listeners {
                listener();
            }
        }
        Ok(())
    }

    pub(crate) fn firefox_paths(&self, records: &[ExtensionRecord]) -> Vec<String> {
        let mut loaded = HashMap::new();
        let mut paths = Vec::new();
        for record in records.iter().filter(|record| record.enabled) {
            if let Some(build) = record.build(BrowserMode::Browse) {
                loaded.insert(record.id.clone(), build.stamp.clone());
                paths.push(build.path.clone());
            }
        }
        *self.firefox.lock().unwrap_or_else(PoisonError::into_inner) = Some(loaded);
        paths
    }

    pub(crate) fn firefox_closed(&self) {
        *self.firefox.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    pub(crate) fn on_restart_needed(&self, listener: &Arc<dyn Fn() + Send + Sync>) {
        let mut list = self.restart.lock().unwrap_or_else(PoisonError::into_inner);
        list.push(Arc::downgrade(listener));
    }
}
