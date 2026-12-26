//! Checks what a provider answers: only declared calls of a finished answer reach the agent.

use std::collections::{HashSet, VecDeque};
use std::sync::Arc;

use fl_base::json::stringify;
use fl_base::{Error, Result};
use fl_events::provider::{ModelEvent, ModelRequest, StopReason, ToolChoice};
use fl_ports::ModelStream;
use futures_util::{StreamExt, stream};
use serde_json::{Value, json};

use super::Vault;

const MAX_CALL_BYTES: usize = 1024 * 1024;
const MAX_CALLS: usize = 128;
const MAX_TEXT_BYTES: usize = 16 * 1024 * 1024;

/// The answer with tags in place of secrets, or an error where the provider breaks the rules.
pub(super) fn inspect(
    vault: Arc<Vault>,
    source: ModelStream,
    request: &ModelRequest,
) -> ModelStream {
    let start = Some((source, Inspector::new(vault, request), VecDeque::new()));
    let events = stream::unfold(start, |state| async move {
        let (mut source, mut inspector, mut ready) = state?;
        loop {
            if let Some(event) = ready.pop_front() {
                return Some((Ok(event), Some((source, inspector, ready))));
            }
            let step = match source.next().await {
                Some(event) => event.and_then(|event| inspector.take(event)),
                None if inspector.is_complete => return None,
                None => Err(failure(
                    "Protected provider response ended without completion",
                )),
            };
            match step {
                Ok(events) => ready.extend(events),
                Err(error) => return Some((Err(error), None)),
            }
        }
    });
    events.boxed()
}

fn failure(message: &str) -> Error {
    Error::invalid(format!("Provider protection: {message}"))
}

struct Inspector {
    vault: Arc<Vault>,
    declared: HashSet<String>,
    may_call: bool,
    /// Text, reasoning, data and calls wait for the end, because a secret can be split between
    /// pieces and one part can tell that a word of another is a secret.
    /// shortcut: nothing shows while the answer is written; a scanner that works piece by piece
    /// could let the text through as it comes.
    reasoning: String,
    text: String,
    metadata: Vec<Value>,
    calls: Vec<Call>,
    ids: HashSet<String>,
    call_bytes: usize,
    text_bytes: usize,
    is_complete: bool,
}

struct Call {
    id: String,
    name: String,
    args: Value,
    extra_content: Option<Value>,
}

impl Inspector {
    fn new(vault: Arc<Vault>, request: &ModelRequest) -> Self {
        let tools = request
            .tools
            .iter()
            .chain(request.deferred_tools.iter().flatten());
        Self {
            vault,
            declared: tools.map(|tool| tool.name.clone()).collect(),
            may_call: request.tool_choice != Some(ToolChoice::None),
            reasoning: String::new(),
            text: String::new(),
            metadata: Vec::new(),
            calls: Vec::new(),
            ids: HashSet::new(),
            call_bytes: 0,
            text_bytes: 0,
            is_complete: false,
        }
    }

    /// The events that may go on now.
    fn take(&mut self, event: ModelEvent) -> Result<Vec<ModelEvent>> {
        if self.is_complete {
            return Err(failure("Provider sent data after its terminal event"));
        }
        match event {
            ModelEvent::ToolCallProgress { delta, .. } => {
                // The pieces of a call are not shown, a secret can be split between them.
                self.count_call(delta.map_or(0, |delta| delta.len()))?;
            }
            ModelEvent::ToolCall {
                id,
                name,
                args,
                extra_content,
            } => {
                self.take_call(Call {
                    id,
                    name,
                    args,
                    extra_content,
                })?;
            }
            ModelEvent::Text { delta } => {
                self.count_text(delta.len(), "Provider text exceeds the inspection limit")?;
                self.text.push_str(&delta);
            }
            ModelEvent::Reasoning { delta } => {
                self.count_text(delta.len(), "Provider text exceeds the inspection limit")?;
                self.reasoning.push_str(&delta);
            }
            ModelEvent::ProviderData { data } => {
                let bytes = stringify(&data).len();
                self.count_text(bytes, "Provider metadata exceeds the inspection limit")?;
                self.metadata.push(data);
            }
            ModelEvent::Done { reason, response } => {
                self.is_complete = true;
                if !self.calls.is_empty() && reason != StopReason::ToolUse {
                    return Err(failure("Provider did not complete its tool calls"));
                }
                let mut events = self.finish();
                events.push(ModelEvent::Done { reason, response });
                return Ok(events);
            }
            ModelEvent::Route {
                provider,
                model,
                reason,
            } => {
                self.vault.learn(&reason);
                let reason = self.vault.mask(&reason);
                return Ok(vec![ModelEvent::Route {
                    provider,
                    model,
                    reason,
                }]);
            }
            other @ (ModelEvent::Response { .. } | ModelEvent::Usage { .. }) => {
                return Ok(vec![other]);
            }
        }
        Ok(Vec::new())
    }

    fn take_call(&mut self, call: Call) -> Result<()> {
        if !self.may_call || !self.declared.contains(&call.name) {
            return Err(failure("Provider returned an undeclared tool call"));
        }
        if call.id.is_empty() || !self.ids.insert(call.id.clone()) {
            return Err(failure("Provider reused a tool call ID"));
        }
        let mut sent = json!({ "args": call.args });
        if let Some(extra) = &call.extra_content {
            sent["extraContent"] = extra.clone();
        }
        self.count_call(stringify(&sent).len())?;
        if self.calls.len() >= MAX_CALLS {
            return Err(failure("Provider tool arguments exceed the limit"));
        }
        self.calls.push(call);
        Ok(())
    }

    fn count_call(&mut self, bytes: usize) -> Result<()> {
        self.call_bytes += bytes;
        if self.call_bytes > MAX_CALL_BYTES {
            return Err(failure("Provider tool arguments exceed the limit"));
        }
        Ok(())
    }

    fn count_text(&mut self, bytes: usize, message: &str) -> Result<()> {
        self.text_bytes += bytes;
        if self.text_bytes > MAX_TEXT_BYTES {
            return Err(failure(message));
        }
        Ok(())
    }

    /// Everything that waited: reasoning, text, data and calls.
    fn finish(&mut self) -> Vec<ModelEvent> {
        let vault = &self.vault;
        vault.learn(&self.reasoning);
        vault.learn(&self.text);
        self.metadata
            .iter()
            .for_each(|data| vault.learn_value(data));
        for call in &self.calls {
            vault.learn_value(&call.args);
            call.extra_content
                .iter()
                .for_each(|data| vault.learn_value(data));
        }
        let mut events = Vec::new();
        if !self.reasoning.is_empty() {
            events.push(ModelEvent::Reasoning {
                delta: vault.mask(&self.reasoning),
            });
        }
        if !self.text.is_empty() {
            events.push(ModelEvent::Text {
                delta: vault.mask(&self.text),
            });
        }
        let metadata = std::mem::take(&mut self.metadata).into_iter();
        events.extend(metadata.map(|data| ModelEvent::ProviderData {
            data: vault.mask_value(data),
        }));
        let calls = std::mem::take(&mut self.calls).into_iter();
        events.extend(calls.map(|call| ModelEvent::ToolCall {
            id: call.id,
            name: call.name,
            args: vault.mask_value(call.args),
            extra_content: call.extra_content.map(|data| vault.mask_value(data)),
        }));
        events
    }
}
