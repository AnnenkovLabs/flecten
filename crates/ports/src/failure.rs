//! How a tool fails, as far as another attempt and the model go.

use fl_base::Error;
use fl_base::error::{Code, codes};
use fl_proto::str_enum;

str_enum!(
    /// `Transient` is worth another attempt; the others are final. The name goes into
    /// `data.errorKind` or `data.kind` of the result.
    ToolFailureKind {
        Transient = "transient", Validation = "validation", Permission = "permission",
        Timeout = "timeout", Aborted = "aborted", Client = "client",
    }
);

/// An error of a tool whose kind the registry reads.
pub fn tool_failure(kind: ToolFailureKind, message: &str) -> Error {
    Error::new(failure_code(kind), message).with_detail(kind)
}

/// The kind `tool_failure` gave an error; `None` for errors of other code.
pub fn tool_failure_kind(error: &Error) -> Option<ToolFailureKind> {
    error.detail::<ToolFailureKind>().copied()
}

fn failure_code(kind: ToolFailureKind) -> Code {
    match kind {
        ToolFailureKind::Transient => codes::IO,
        ToolFailureKind::Validation | ToolFailureKind::Client => codes::INVALID_INPUT,
        ToolFailureKind::Permission => codes::PERMISSION_DENIED,
        ToolFailureKind::Timeout => codes::TIMEOUT,
        ToolFailureKind::Aborted => codes::CANCELLED,
    }
}
