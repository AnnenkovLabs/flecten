//! The tool calls that run now.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_base::{Abort, Code, Error};

/// Reason of a call that the user cancelled from its card. A stopped run has another one.
pub const CALL_CANCELLED: Code = Code::new("call_cancelled");

struct Call {
    id: String,
    signal: Abort,
}

/// The calls in the order they started.
type Running = Mutex<Vec<Arc<Call>>>;

fn lock(running: &Running) -> MutexGuard<'_, Vec<Arc<Call>>> {
    running.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Running tool calls by id. Each has a signal of its own below that of the run, so the user can
/// cancel one long call with its processes and the run goes on. Clones share the calls.
#[derive(Clone, Default)]
pub struct ToolCalls(Arc<Running>);

/// One running call. It leaves the list when this is dropped.
pub struct CallScope {
    call: Arc<Call>,
    running: Arc<Running>,
}

impl CallScope {
    /// Stops the work of the call.
    pub fn signal(&self) -> &Abort {
        &self.call.signal
    }

    /// Whether the user cancelled this call, not the run around it.
    pub fn cancelled(&self) -> bool {
        let reason = self.call.signal.reason();
        reason.is_some_and(|reason| reason.code == CALL_CANCELLED)
    }
}

impl Drop for CallScope {
    fn drop(&mut self) {
        // A call with the same id may have started since; only this one leaves.
        lock(&self.running).retain(|call| !Arc::ptr_eq(call, &self.call));
    }
}

impl ToolCalls {
    /// Adds a call that also stops with `parent`.
    pub fn open(&self, call_id: &str, parent: &Abort) -> CallScope {
        let call = Arc::new(Call {
            id: call_id.to_owned(),
            signal: parent.child(),
        });
        let mut running = lock(&self.0);
        running.retain(|other| other.id != call_id);
        running.push(call.clone());
        CallScope {
            call,
            running: self.0.clone(),
        }
    }

    /// Cancels one call; false when it does not run or already stops.
    pub fn cancel(&self, call_id: &str) -> bool {
        let running = lock(&self.0).clone();
        let call = running.iter().find(|call| call.id == call_id);
        let Some(call) = call.filter(|call| !call.signal.is_aborted()) else {
            return false;
        };
        call.signal.abort(Error::new(CALL_CANCELLED, "cancelled"));
        true
    }

    /// Ids of the running calls.
    pub fn running(&self) -> Vec<String> {
        lock(&self.0).iter().map(|call| call.id.clone()).collect()
    }

    /// Stops every call for the same reason.
    pub fn abort_all(&self, reason: &Error) {
        let running = lock(&self.0).clone();
        for call in running {
            call.signal.abort(reason.clone());
        }
    }
}
