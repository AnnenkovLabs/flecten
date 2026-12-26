//! Refusals with a code that a client translates.

use fl_base::json::JsonObject;
use fl_base::{Error, codes};

/// What the response to a failed command says beside `ok` and `error`.
#[derive(Debug, Clone, PartialEq)]
pub struct Refusal {
    /// The `code` of the response, such as `busy` or `chat_moved`.
    pub code: String,
    /// More fields of the response. They also take the place of `error`, as Atlas needs it.
    pub fields: JsonObject,
}

/// An error whose response carries this code.
pub fn refusal(code: &str, message: &str) -> Error {
    refusal_with(code, message, JsonObject::new())
}

/// `refusal` with more fields for the response.
pub fn refusal_with(code: &str, message: &str, fields: JsonObject) -> Error {
    Error::new(codes::INVALID_INPUT, message).with_detail(Refusal {
        code: code.into(),
        fields,
    })
}

/// The refusal in an error; `None` for an ordinary failure, which has only a message.
pub fn refusal_of(error: &Error) -> Option<&Refusal> {
    error.detail::<Refusal>()
}
