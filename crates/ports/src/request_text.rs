//! The free text of a model request, for whoever has to change it before it leaves.

use std::borrow::Cow;
use std::sync::Arc;

use fl_base::json::JsonObject;
use fl_base::redact::{has_used_secrets, hide_used_secrets};
use fl_events::message::Message;
use fl_events::provider::{ModelRequest, ToolSchema};
use serde_json::Value;

/// A place with free text.
pub enum RequestText<'a> {
    Text(&'a mut String),
    Data(&'a mut Value),
    Fields(&'a mut JsonObject),
}

/// Shows every place with free text. Names, ids and settings are left out: a short secret that
/// equals one of them must not break the request.
pub fn visit_request_text(request: &mut ModelRequest, see: &mut dyn FnMut(RequestText)) {
    see(RequestText::Text(&mut request.system));
    if let Some(text) = &mut request.system_dynamic {
        see(RequestText::Text(text));
    }
    for message in Arc::make_mut(&mut request.messages) {
        visit_message(message, see);
    }
    let waiting = request.deferred_tools.iter_mut().flatten();
    for ToolSchema {
        description,
        parameters,
        ..
    } in Arc::make_mut(&mut request.tools).iter_mut().chain(waiting)
    {
        see(RequestText::Text(description));
        see(RequestText::Fields(parameters));
    }
    if let Some(format) = &mut request.response_format {
        see(RequestText::Fields(&mut format.schema));
    }
}

fn visit_message(message: &mut Message, see: &mut dyn FnMut(RequestText)) {
    match message {
        Message::User(user) => {
            see(RequestText::Text(&mut user.content));
            for image in user.images.iter_mut().flatten() {
                let names = image.name.iter_mut().chain(&mut image.path);
                names.for_each(|name| see(RequestText::Text(name)));
            }
        }
        Message::Assistant(answer) => {
            see(RequestText::Text(&mut answer.content));
            see(RequestText::Text(&mut answer.reasoning));
            for call in &mut answer.tool_calls {
                see(RequestText::Data(&mut call.args));
                call.extra_content
                    .iter_mut()
                    .for_each(|data| see(RequestText::Data(data)));
            }
            answer
                .provider_data
                .iter_mut()
                .for_each(|data| see(RequestText::Data(data)));
        }
        Message::Tool(tool) => {
            see(RequestText::Text(&mut tool.content));
            tool.load_note
                .iter_mut()
                .for_each(|note| see(RequestText::Text(note)));
        }
    }
}

/// The request without the passwords and codes that the browser used. They leave for no provider,
/// protected or not. Costs nothing until one is used.
pub fn without_used_secrets(mut request: ModelRequest) -> ModelRequest {
    if has_used_secrets() {
        visit_request_text(&mut request, &mut |place| match place {
            RequestText::Text(text) => hide(text),
            RequestText::Data(data) => hide_in(data),
            RequestText::Fields(fields) => fields.values_mut().for_each(hide_in),
        });
    }
    request
}

fn hide(text: &mut String) {
    if let Cow::Owned(hidden) = hide_used_secrets(text) {
        *text = hidden;
    }
}

fn hide_in(value: &mut Value) {
    match value {
        Value::String(text) => hide(text),
        Value::Array(items) => items.iter_mut().for_each(hide_in),
        Value::Object(fields) => fields.values_mut().for_each(hide_in),
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}
