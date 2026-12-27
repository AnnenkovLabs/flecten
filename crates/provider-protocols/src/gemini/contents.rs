//! The history as the contents of a Gemini request, and ids for calls that Gemini gave none.

use fl_base::Result;
use fl_base::time::now_ms;
use fl_events::message::{AssistantMessage, Message, ToolMessage};
use fl_events::tool::ToolCall;
use serde_json::{Value, json};

use crate::fields::{JsonObject, list, object, text};
use crate::input_media::{gemini_media, user_parts};

const OWN_ID: &str = "call_gemini_";

/// An id for a call without one. It serves this side only and never goes to the API.
pub(super) fn own_id(number: u64) -> String {
    format!("{OWN_ID}{number}_{}", now_ms())
}

/// The start of a call or a result: its id, when the API gave it.
fn with_id(id: &str) -> JsonObject {
    if id.is_empty() || id.starts_with(OWN_ID) {
        JsonObject::new()
    } else {
        object(json!({ "id": id }))
    }
}

/// The parts of an answer as the API sent them.
fn native_parts(message: &AssistantMessage) -> Option<Vec<Value>> {
    let data = message.provider_data.as_ref()?.as_object()?;
    list(data, "parts")
        .filter(|parts| text(data, "kind") == Some("gemini") && !parts.is_empty())
        .cloned()
}

fn call_part(call: &ToolCall) -> Value {
    let mut function = with_id(&call.id);
    function.insert("name".into(), call.name.as_str().into());
    function.insert("args".into(), call.args.clone());
    let mut part = object(json!({ "functionCall": function }));
    let extra = call.extra_content.as_ref().and_then(Value::as_object);
    if let Some(signature) = extra.and_then(|extra| text(extra, "thoughtSignature")) {
        part.insert("thoughtSignature".into(), signature.into());
    }
    Value::Object(part)
}

fn model_parts(message: &AssistantMessage) -> Vec<Value> {
    let text = Some(&message.content).filter(|content| !content.is_empty());
    let text = text.map(|content| json!({ "text": content }));
    let calls = message.tool_calls.iter().map(call_part);
    text.into_iter().chain(calls).collect()
}

fn result_part(message: &ToolMessage) -> Value {
    let mut response = object(json!({ "result": message.content }));
    if message.is_error == Some(true) {
        response.insert("error".into(), true.into());
    }
    let mut function = with_id(&message.tool_call_id);
    function.insert("name".into(), message.name.as_str().into());
    function.insert("response".into(), response.into());
    json!({ "functionResponse": function })
}

/// Gemini 3 refuses a step whose first call has no thought signature. A call that another model
/// wrote has none, and this is the value Google gives for that case.
const NO_SIGNATURE: &str = "skip_thought_signature_validator";

fn sign_first_call(parts: &mut [Value]) {
    let is_call = |part: &&mut JsonObject| part.contains_key("functionCall");
    let mut calls = parts
        .iter_mut()
        .filter_map(Value::as_object_mut)
        .filter(is_call);
    let first = calls.next();
    // A signature on any of them shows that Gemini wrote the step itself.
    if let Some(part) = first
        && !part.contains_key("thoughtSignature")
        && !calls.any(|call| call.contains_key("thoughtSignature"))
    {
        part.insert("thoughtSignature".into(), NO_SIGNATURE.into());
    }
}

/// Turns of one side in a row become one, because the API wants the sides to alternate.
pub(super) fn gemini_contents(messages: &[Message], wants_signatures: bool) -> Result<Vec<Value>> {
    let mut contents: Vec<(&str, Vec<Value>)> = Vec::new();
    for message in messages {
        let (role, mut parts) = match message {
            Message::User(user) => {
                let part = |content: String| json!({ "text": content });
                ("user", user_parts(user, part, gemini_media)?)
            }
            Message::Tool(tool) => ("user", vec![result_part(tool)]),
            Message::Assistant(answer) => {
                let mut parts = native_parts(answer).unwrap_or_else(|| model_parts(answer));
                if wants_signatures {
                    sign_first_call(&mut parts);
                }
                ("model", parts)
            }
        };
        match contents.last_mut() {
            _ if parts.is_empty() => {}
            Some(("user", last)) if role == "user" => last.append(&mut parts),
            _ => contents.push((role, parts)),
        }
    }
    let contents = contents.into_iter();
    Ok(contents
        .map(|(role, parts)| json!({ "role": role, "parts": parts }))
        .collect())
}
