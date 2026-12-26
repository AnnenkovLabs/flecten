//! Refusals with a code that a client translates.

use fl_base::Error;
use fl_ports::{refusal, refusal_of};
use fl_proto_services::moves::MoveErrorCode;

/// After these commands the session list reads differently.
pub const LIST_CHANGES: [&str; 2] = ["chat.move.land", "chat.move.settle"];

/// A turn on a chat that left.
pub(crate) const CHAT_MOVED: &str = "chat_moved";

/// A refusal of a move with its code.
pub fn move_error(code: MoveErrorCode, message: &str) -> Error {
    refusal(code.as_str(), message)
}

/// The code a runtime sends beside the message of a failed command.
pub fn refusal_code(error: &Error) -> Option<&str> {
    refusal_of(error).map(|refused| refused.code.as_str())
}

/// The reason of a move that `error` stands for, when it is one.
pub(crate) fn move_code(error: &Error) -> Option<MoveErrorCode> {
    let code = refusal_code(error)?;
    MoveErrorCode::ALL
        .iter()
        .copied()
        .find(|known| known.as_str() == code)
}

pub(crate) fn failed(message: impl AsRef<str>) -> Error {
    move_error(MoveErrorCode::Failed, message.as_ref())
}
