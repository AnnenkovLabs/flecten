//! The tool calls in an answer of the Responses API.

use fl_base::Result;
use fl_base::json::parse_tool_args;
use fl_base::strings::trim;
use fl_events::provider::ModelEvent;
use fl_provider_wire::tool_argument_object;
use indexmap::IndexMap;
use serde_json::Value;

use crate::adapter::Call;
use crate::fields::{JsonObject, count, filled, has_type, text};

pub(super) fn is_tool_call(item: &JsonObject) -> bool {
    super::video::native(item)
        || has_type(item, "function_call")
        || has_type(item, "custom_tool_call")
}

/// The arguments of an item, or the free text of a custom call.
fn item_arguments(item: &JsonObject) -> &str {
    let input = text(item, "input").filter(|_| has_type(item, "custom_tool_call"));
    input
        .or_else(|| text(item, "arguments"))
        .unwrap_or_default()
}

#[derive(Default)]
struct StreamCall {
    item_id: String,
    call_id: String,
    index: u64,
    is_custom: bool,
    name: String,
    arguments: String,
    is_done: bool,
    is_emitted: bool,
}

impl StreamCall {
    fn new(item: &JsonObject, key: &str, index: u64) -> Self {
        Self {
            item_id: text(item, "id").unwrap_or_default().to_owned(),
            call_id: call_id(item).unwrap_or(key).to_owned(),
            index,
            is_custom: has_type(item, "custom_tool_call"),
            name: text(item, "name").unwrap_or_default().to_owned(),
            arguments: item_arguments(item).to_owned(),
            ..Self::default()
        }
    }

    /// A call without a name cannot run.
    fn is_waiting(&self) -> bool {
        !self.is_emitted && !self.name.is_empty()
    }

    fn emit(&mut self, call: &Call) -> Result<()> {
        let args = if self.is_custom {
            parse_tool_args(self.arguments.as_str().into(), false)
        } else {
            let arguments = Some(trim(&self.arguments)).filter(|text| !text.is_empty());
            tool_argument_object(arguments.unwrap_or("{}").into())?.into()
        };
        self.is_emitted = true;
        call.emit(ModelEvent::ToolCall {
            id: self.call_id.clone(),
            name: self.name.clone(),
            args,
            extra_content: None,
        });
        Ok(())
    }

    /// The call as an item to send back.
    fn into_item(self) -> Value {
        let mut item = JsonObject::new();
        let mut put = |key: &str, value: String| item.insert(key.to_owned(), value.into());
        let kind = if self.is_custom {
            "custom_tool_call"
        } else {
            "function_call"
        };
        put("type", kind.to_owned());
        if !self.item_id.is_empty() {
            put("id", self.item_id);
        }
        put("call_id", self.call_id);
        put("name", self.name);
        if self.is_custom {
            put("input", self.arguments);
        } else if trim(&self.arguments).is_empty() {
            put("arguments", "{}".to_owned());
        } else {
            put("arguments", self.arguments);
        }
        Value::Object(item)
    }
}

/// The id that the result of a call names; some providers send only the id of the item.
fn call_id(item: &JsonObject) -> Option<&str> {
    let own = item.get("call_id").and_then(Value::as_str);
    own.or_else(|| text(item, "id")).filter(|id| !id.is_empty())
}

/// Calls by the id of their item, else by their own id, else by their place in the output.
#[derive(Default)]
pub(super) struct StreamCalls(IndexMap<String, StreamCall>);

impl StreamCalls {
    fn place(&self, event: &JsonObject) -> u64 {
        count(event, "output_index").unwrap_or(self.0.len() as u64)
    }

    /// An item began.
    pub fn begin(&mut self, event: &JsonObject, item: &JsonObject, call: &Call) {
        if super::video::native(item) {
            return;
        }
        let index = self.place(event);
        let key = item_key(item, index);
        let new = StreamCall::new(item, &key, index);
        if !new.name.is_empty() {
            call.progress(index, Some(&new.name), None);
        }
        if !new.arguments.is_empty() {
            call.progress(index, None, Some(&new.arguments));
        }
        self.0.insert(key, new);
    }

    /// The call that an event about arguments belongs to.
    fn of_event(&mut self, event: &JsonObject) -> Option<&mut StreamCall> {
        let id = text(event, "item_id").unwrap_or_default();
        if self.0.contains_key(id) {
            return self.0.get_mut(id);
        }
        self.0.get_mut(&place_key(count(event, "output_index")?))
    }

    pub fn extend(&mut self, event: &JsonObject, call: &Call) {
        let Some(delta) = text(event, "delta") else {
            return;
        };
        if let Some(known) = self.of_event(event) {
            known.arguments.push_str(delta);
            call.progress(known.index, None, Some(delta));
        }
    }

    /// The arguments are whole; `arguments` repeats them when the provider does.
    pub fn end_arguments(&mut self, event: &JsonObject, arguments: Option<&str>, call: &Call) {
        if let Some(known) = self.of_event(event) {
            if let Some(arguments) = arguments {
                arguments.clone_into(&mut known.arguments);
            }
            known.is_done = true;
            known.emit_early(call);
        }
    }

    /// An item is over. One that the output limit cut off says so and must not run.
    pub fn end(&mut self, event: &JsonObject, item: &JsonObject, call: &Call) {
        if super::video::native(item) {
            return;
        }
        let index = self.place(event);
        let key = item_key(item, index);
        let id = call_id(item).unwrap_or_default();
        let known = [key.as_str(), id, &place_key(index)]
            .into_iter()
            .find_map(|key| self.0.get_index_of(key));
        let known = match known.and_then(|at| self.0.get_index_mut(at)) {
            Some((_, known)) => {
                let arguments = item_arguments(item);
                if !arguments.is_empty() || known.arguments.is_empty() {
                    arguments.clone_into(&mut known.arguments);
                }
                if known.name.is_empty() {
                    text(item, "name")
                        .unwrap_or_default()
                        .clone_into(&mut known.name);
                }
                known
            }
            None => {
                let new = StreamCall::new(item, &key, index);
                self.0.entry(key).or_insert(new)
            }
        };
        known.is_done = !has_status(item, "incomplete");
        if known.is_done {
            known.emit_early(call);
        }
    }

    /// Takes in a call from the full output at the end of the answer.
    pub fn complete(&mut self, item: &JsonObject, is_whole: bool) {
        let key = item_key(item, self.0.len() as u64);
        let id = call_id(item).unwrap_or_default();
        let item_id = text(item, "id").unwrap_or_default();
        let is_same = |known: &StreamCall| {
            (!id.is_empty() && known.call_id == id)
                || (!item_id.is_empty() && known.item_id == item_id)
        };
        let known = [key.as_str(), id]
            .into_iter()
            .find_map(|key| self.0.get_index_of(key))
            .or_else(|| self.0.values().position(is_same));
        let Some((_, known)) = known.and_then(|at| self.0.get_index_mut(at)) else {
            let mut new = StreamCall::new(item, &key, self.0.len() as u64);
            new.is_done = is_whole;
            self.0.insert(key, new);
            return;
        };
        if known.is_emitted {
            return;
        }
        let set = |target: &mut String, value: &str| {
            if !value.is_empty() {
                value.clone_into(target);
            }
        };
        set(&mut known.arguments, item_arguments(item));
        set(&mut known.name, text(item, "name").unwrap_or_default());
        set(&mut known.call_id, id);
        set(&mut known.item_id, item_id);
        known.is_done |= is_whole;
    }

    /// Emits the calls that are left. An answer that was cut off can end inside a call, which is
    /// left out; everywhere else broken arguments are an error.
    pub fn emit_rest(&mut self, is_cut: bool, call: &Call) -> Result<()> {
        for known in self.0.values_mut().filter(|known| known.is_waiting()) {
            if is_cut && !known.is_done {
                continue;
            }
            match known.emit(call) {
                Err(error) if !is_cut => return Err(error),
                _ => {}
            }
        }
        Ok(())
    }

    /// Puts the calls that ran into `items`, once each, and takes out the ones that did not: the
    /// API refuses a call without a result. Tells whether any ran.
    pub fn settle(self, items: &mut Vec<Value>) -> bool {
        let ran: Vec<StreamCall> = self
            .0
            .into_values()
            .filter(|call| call.is_emitted)
            .collect();
        if items.is_empty() {
            return !ran.is_empty();
        }
        let id_of = |item: &Value| {
            let item = item
                .as_object()
                .filter(|item| is_tool_call(item) && !super::video::native(item))?;
            Some(text(item, "call_id").unwrap_or_default().to_owned())
        };
        items.retain(|item| id_of(item).is_none_or(|id| ran.iter().any(|call| call.call_id == id)));
        let recorded: Vec<String> = items.iter().filter_map(id_of).collect();
        let has_calls = !ran.is_empty();
        let missing = ran
            .into_iter()
            .filter(|call| !recorded.contains(&call.call_id));
        items.extend(missing.map(StreamCall::into_item));
        has_calls
    }
}

impl StreamCall {
    /// Emits a call as soon as it is whole. Broken arguments wait for the end of the answer, which
    /// tells whether it was cut off.
    fn emit_early(&mut self, call: &Call) {
        if self.is_waiting() {
            let _ = self.emit(call);
        }
    }
}

pub(super) fn has_status(item: &JsonObject, status: &str) -> bool {
    text(item, "status") == Some(status)
}

fn place_key(index: u64) -> String {
    format!("idx_{index}")
}

fn item_key(item: &JsonObject, index: u64) -> String {
    let id = filled(item, "id").or_else(|| call_id(item));
    id.map_or_else(|| place_key(index), str::to_owned)
}
