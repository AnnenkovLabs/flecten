//! Puts tags into the free text of a request. Names, ids and settings stay as they are, so that a
//! short secret that equals one of them cannot break the request.

use fl_events::provider::ModelRequest;
use fl_ports::{RequestText, visit_request_text};
use serde_json::Value;

use super::Vault;

/// The request with tags in place of secrets. Everything is searched before anything is changed,
/// because one message can tell that a word of another is a secret.
pub(super) fn protect(vault: &Vault, mut request: ModelRequest) -> ModelRequest {
    visit_request_text(&mut request, &mut |place| match place {
        RequestText::Text(text) => vault.learn(text),
        RequestText::Data(data) => vault.learn_value(data),
        RequestText::Fields(fields) => vault.learn_fields(fields),
    });
    visit_request_text(&mut request, &mut |place| match place {
        RequestText::Text(text) => *text = vault.mask(text),
        RequestText::Data(data) => *data = vault.mask_value(data.take()),
        RequestText::Fields(fields) => {
            if let Value::Object(masked) = vault.mask_value(Value::Object(std::mem::take(fields))) {
                *fields = masked;
            }
        }
    });
    request
}
