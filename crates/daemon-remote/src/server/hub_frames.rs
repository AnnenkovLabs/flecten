//! The frames of the link that both ends read and write.

use fl_base::json::{self, JsonObject};
use fl_proto_services::server::LinkFrame;
use serde_json::Value;

/// A frame as its JSON text.
pub(crate) fn text(frame: &LinkFrame) -> String {
    serde_json::to_string(frame).unwrap_or_default()
}

/// A frame of the other side; `None` when it is no frame.
pub(crate) fn read(text: &str) -> Option<LinkFrame> {
    LinkFrame::parse(json::parse(text).ok()?).ok()
}

/// The answer to a call or a forward.
pub(crate) fn result(id: String, outcome: Result<Value, String>) -> LinkFrame {
    let (ok, value, error) = match outcome {
        Ok(value) => (true, Some(value), None),
        Err(error) => (false, None, Some(error)),
    };
    LinkFrame::Result {
        id,
        ok,
        value,
        error,
    }
}

/// Why a runtime answered `ok: false`, if it did.
pub(crate) fn failure(reply: &Value) -> Option<Option<&str>> {
    (reply.get("ok") == Some(&Value::Bool(false))).then(|| reply["error"].as_str())
}

pub(crate) fn string<'a>(message: &'a JsonObject, key: &str) -> Option<&'a str> {
    message.get(key).and_then(Value::as_str)
}
