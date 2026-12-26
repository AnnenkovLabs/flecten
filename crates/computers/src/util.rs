use std::sync::{Mutex, MutexGuard, PoisonError};

use fl_base::{Error, utf16};
use fl_daemon_core::{ProblemCode, refuse, refuse_because};
use fl_proto_services::computers::ComputerErrorCode;

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The first `max` UTF-16 units of `text`, never half a character.
pub(crate) fn head(text: &str, max: usize) -> String {
    let mut units = 0;
    text.chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= max
        })
        .collect()
}

/// The last `max` UTF-16 units of `text`.
pub(crate) fn tail(text: &str, max: usize) -> &str {
    let mut skip = utf16::len(text).saturating_sub(max);
    let mut chars = text.chars();
    while skip > 0 {
        let Some(c) = chars.next() else { break };
        skip = skip.saturating_sub(c.len_utf16());
    }
    chars.as_str()
}

/// How this computer names itself to others.
pub(crate) fn computer_name() -> String {
    let name = head(&fl_base::env::host_name(), 80);
    if name.is_empty() {
        "Computer".into()
    } else {
        name
    }
}

pub(crate) fn command_refused(message: impl Into<String>) -> Error {
    refuse(409, ProblemCode::CommandRefused, message)
}

/// A computer that was not added or reached, with why.
pub(crate) fn refusal(reason: ComputerErrorCode, message: impl Into<String>) -> Error {
    refuse_because(409, ProblemCode::CommandRefused, message, Some(reason))
}

pub(crate) fn offline() -> Error {
    command_refused("The computer is offline.")
}

/// A place in a queue of writes, taken at the call.
pub(crate) fn turn(
    queue: &fl_base::Serializer,
) -> fl_base::BoxFuture<'static, fl_base::Result<fl_base::Turn>> {
    queue.turn(&fl_base::Abort::new())
}
