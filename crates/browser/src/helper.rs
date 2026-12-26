//! The one helper process of a runtime. It starts when a chat first opens a browser.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use fl_base::js::{self, HelperProcess, Peer, Service};
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_browser_extensions::{Chrome, Loadable};
use serde_json::{Value, json};

use crate::BROWSER_FAILED;

/// How long the browsers may take to close, their sign-ins saved.
const CLEANUP: Duration = Duration::from_secs(15);

#[derive(Default)]
pub(crate) struct Helper {
    slot: Mutex<Slot>,
    #[cfg(target_os = "macos")]
    pub(crate) browsers: crate::left::Browsers,
}

#[derive(Default)]
struct Slot {
    process: Option<Arc<HelperProcess>>,
    /// The runtime ends, so none starts any more.
    disposed: bool,
}

impl Helper {
    fn slot(&self) -> MutexGuard<'_, Slot> {
        self.slot.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn running(&self) -> Option<Arc<Peer>> {
        let slot = self.slot();
        let process = slot.process.as_ref()?;
        (!process.peer.ended.is_aborted()).then(|| Arc::clone(&process.peer))
    }

    /// Remembers which browsers run, for the end of a helper that cannot close them.
    #[cfg(target_os = "macos")]
    pub(crate) async fn note_browsers(&self) {
        let process = self.slot().process.clone();
        if let Some(id) = process.and_then(|process| process.id) {
            self.browsers.note(id).await;
        }
    }

    /// The running one, or a new one; says whether it is new.
    pub(crate) fn start(&self, service: Weak<dyn Service>) -> Result<(Arc<Peer>, bool)> {
        let mut slot = self.slot();
        if slot.disposed {
            return Err(Error::cancelled());
        }
        if let Some(process) = &slot.process
            && !process.peer.ended.is_aborted()
        {
            return Ok((Arc::clone(&process.peer), false));
        }
        let command = js::browser_host_command()?;
        let stopped = "The browser stopped".to_owned();
        let folder = std::env::temp_dir();
        let process = HelperProcess::start(command, &folder, BROWSER_FAILED, stopped)?;
        process.peer.serve_with(service);
        let peer = Arc::clone(&process.peer);
        slot.process = Some(Arc::new(process));
        Ok((peer, true))
    }

    pub(crate) fn notify(&self, method: &str, params: Value) {
        if let Some(peer) = self.running() {
            peer.notify(method, params);
        }
    }

    /// Ends the process unless `used` says, while none can start, that it is needed.
    pub(crate) async fn end_unless(&self, used: &(dyn Fn() -> bool + Sync)) {
        let process = {
            let mut slot = self.slot();
            if used() {
                return;
            }
            slot.process.take()
        };
        close(process).await;
    }

    pub(crate) async fn dispose(&self) {
        let process = {
            let mut slot = self.slot();
            slot.disposed = true;
            slot.process.take()
        };
        close(process).await;
    }
}

async fn close(process: Option<Arc<HelperProcess>>) {
    if let Some(process) = process {
        // Past its time the process is stopped, and its browsers end with it.
        let _ = process.close(CLEANUP).await;
    }
}

/// The error of a request whose process has ended says so and no more: what the process wrote last
/// may hold words of a page.
pub(crate) fn plain(peer: &Peer, error: Error) -> Error {
    if error.code == BROWSER_FAILED && peer.ended.is_aborted() {
        return Error::new(BROWSER_FAILED, "The browser stopped.");
    }
    error
}

/// The Chromes of the helper, as the extensions reach them.
pub(crate) struct RunningChromes(pub(crate) Arc<Helper>);

/// How long a Chrome may take to load or unload an extension.
const EXTENSION: Duration = Duration::from_secs(60);

impl RunningChromes {
    fn ask(
        &self,
        method: &'static str,
        params: Value,
    ) -> Option<BoxFuture<'static, Result<Value>>> {
        let peer = self.0.running()?;
        let limit = Abort::timeout(EXTENSION);
        let answer = peer.request(peer.next_id(), method, params, &limit);
        Some(Box::pin(async move {
            answer.await.map_err(|error| plain(&peer, error))
        }))
    }
}

impl Chrome for RunningChromes {
    fn set(&self, id: String, load: Option<Loadable>) -> BoxFuture<'static, Result<()>> {
        let params = match load {
            Some(load) => json!({ "id": id, "extension": load }),
            None => json!({ "id": id }),
        };
        let answer = self.ask("extension.set", params);
        Box::pin(async move {
            match answer {
                Some(answer) => answer.await.map(drop),
                None => Ok(()),
            }
        })
    }

    fn runtime_id(&self, id: String) -> BoxFuture<'static, Option<String>> {
        let answer = self.ask("extension.runtimeId", json!({ "id": id }));
        Box::pin(async move { Some(answer?.await.ok()?.as_str()?.to_owned()) })
    }
}
