//! The memory of a project in a session.

use std::sync::Arc;

use fl_agent_context::ChatHistory;
use fl_context::dictionary::memory_allowed;
use fl_memory::{MemoryGate, MemoryRuntime, MemoryRuntimeOptions};
use fl_ports::{MemoryAccess, SessionOptions};

/// The memory of one run, `None` where the session has none. Reading and saving in the background
/// never ask the user; the tool keeps its usual rights.
pub(crate) fn session_memory(
    options: &Arc<SessionOptions>,
    session_id: &str,
    system: &str,
    history: &ChatHistory,
) -> Option<MemoryRuntime> {
    let port = options.memory.clone()?;
    let allowed = |access: MemoryAccess| {
        let (options, session_id) = (options.clone(), session_id.to_owned());
        let gate: MemoryGate = Arc::new(move || {
            let (options, session_id) = (options.clone(), session_id.clone());
            Box::pin(async move { memory_allowed(&options, &session_id, access).await })
        });
        Some(gate)
    };
    Some(MemoryRuntime::new(MemoryRuntimeOptions {
        port,
        automatic_read: allowed(MemoryAccess::Read),
        automatic_write: allowed(MemoryAccess::Write),
        session_id: session_id.to_owned(),
        system: system.to_owned(),
        messages: history.reader(),
        secrets: options
            .secrets
            .as_ref()
            .map(|secrets| secrets())
            .unwrap_or_default(),
    }))
}
