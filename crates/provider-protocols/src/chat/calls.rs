//! The tool calls of a chat completion, put together from their pieces.

use std::collections::{HashMap, HashSet};

use fl_base::json::{parse, unwrap_tool_object};
use fl_base::strings::trim;
use fl_base::time::now_ms;
use fl_events::provider::{ModelEvent, ModelRequest};
use serde_json::Value;

use super::chunk::CallPiece;
use crate::adapter::Call;

#[derive(Default)]
struct PendingCall {
    id: String,
    name: String,
    arguments: String,
    extra_content: Option<Value>,
}

/// The tools that a request offers, by every name the model may use.
pub(super) struct KnownTools<'a> {
    names: HashSet<&'a str>,
    request: &'a ModelRequest,
}

impl<'a> KnownTools<'a> {
    pub fn new(request: &'a ModelRequest) -> Self {
        let deferred = request.deferred_tools.iter().flatten();
        let names = request.tools.iter().chain(deferred);
        Self {
            names: names.map(|tool| tool.name.as_str()).collect(),
            request,
        }
    }

    fn has(&self, name: &str) -> bool {
        let name = trim(name);
        let alias = || {
            let aliases = self.request.tool_aliases.as_ref()?;
            aliases
                .get(name)
                .or_else(|| aliases.get(&name.to_lowercase()))
        };
        self.names.contains(name) || alias().is_some_and(|name| self.names.contains(name.as_str()))
    }
}

/// Calls by the order in which they began. Providers name the call of a piece by its id, by an
/// index, by both, or not at all.
#[derive(Default)]
pub(super) struct PendingCalls {
    calls: Vec<PendingCall>,
    by_id: HashMap<String, usize>,
    by_index: HashMap<u64, usize>,
}

impl PendingCalls {
    pub fn is_empty(&self) -> bool {
        self.calls.is_empty()
    }

    fn slot(&mut self, id: Option<&str>, index: Option<u64>, last: Option<usize>) -> usize {
        let by_id = id.and_then(|id| self.by_id.get(id)).copied();
        let by_index = index.and_then(|index| self.by_index.get(&index)).copied();
        // Some providers give every call the same index; another id is another call.
        let is_same = |slot: &usize| {
            let known = self.calls[*slot].id.as_str();
            id.is_none_or(|id| known.is_empty() || known == id)
        };
        let nameless = last.filter(|_| id.is_none() && index.is_none());
        by_id
            .or_else(|| by_index.filter(is_same))
            .or(nameless)
            .unwrap_or_else(|| {
                self.calls.push(PendingCall::default());
                self.calls.len() - 1
            })
    }

    /// Adds a piece. `last` is the call of the piece before it, and the new one comes back.
    pub fn add(
        &mut self,
        piece: CallPiece,
        last: Option<usize>,
        tools: &KnownTools<'_>,
        call: &Call,
    ) -> usize {
        let id = piece.id.filter(|id| !id.is_empty());
        let slot = self.slot(id.as_deref(), piece.index, last);
        if let Some(index) = piece.index {
            self.by_index.insert(index, slot);
        }
        let pending = &mut self.calls[slot];
        if let Some(id) = id {
            pending.id.clone_from(&id);
            self.by_id.insert(id, slot);
        }
        if piece.extra_content.is_some() {
            pending.extra_content = piece.extra_content;
        }
        let function = piece.function.unwrap_or_default();
        let index = slot as u64;
        if let Some(name) = function.filled_name() {
            // A name comes whole, in pieces, or whole again with every piece of the arguments.
            let is_new =
                pending.name.is_empty() || (name != pending.name && !tools.has(&pending.name));
            if is_new {
                pending.name.push_str(name);
                call.progress(index, Some(&pending.name), None);
            }
        }
        if let Some(arguments) = function.filled_arguments() {
            pending.arguments.push_str(arguments);
            call.progress(index, None, Some(arguments));
        }
        slot
    }

    /// The calls as events, or what is wrong with one. An answer that was cut off leaves out the
    /// calls that are not whole.
    pub fn finish(
        self,
        is_cut: bool,
        tools: &KnownTools<'_>,
    ) -> Result<Vec<ModelEvent>, &'static str> {
        let mut events = Vec::new();
        for (number, mut pending) in self.calls.into_iter().enumerate() {
            // Some servers give a call no id. One of our own serves, as the answer to it is all
            // that names it.
            if pending.id.is_empty() && !trim(&pending.arguments).is_empty() {
                pending.id = format!("call_chat_{number}_{}", now_ms());
            }
            match pending.finish(tools) {
                Ok(event) => events.push(event),
                Err("unknown_tool_call") => return Err("unknown_tool_call"),
                Err(_) if is_cut => {}
                Err(outcome) => return Err(outcome),
            }
        }
        Ok(events)
    }
}

impl PendingCall {
    fn finish(self, tools: &KnownTools<'_>) -> Result<ModelEvent, &'static str> {
        const CUT: &str = "incomplete_tool_arguments";
        let name = trim(&self.name).to_owned();
        let has_nothing = trim(&self.arguments).is_empty();
        let text = if has_nothing && !self.id.is_empty() && !self.name.is_empty() {
            "{}"
        } else {
            &self.arguments
        };
        let args = match parse(text).map_err(|_| CUT)? {
            Value::String(inner) => parse(&inner).map_err(|_| CUT)?,
            value => value,
        };
        let args = unwrap_tool_object(args);
        if self.id.is_empty() || name.is_empty() || !args.is_object() {
            return Err("incomplete_tool_call");
        }
        if !tools.has(&name) {
            return Err("unknown_tool_call");
        }
        Ok(ModelEvent::ToolCall {
            id: self.id,
            name,
            args,
            extra_content: self.extra_content,
        })
    }
}
