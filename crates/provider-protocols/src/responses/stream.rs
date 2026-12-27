//! The answer of the Responses API as events.

use fl_base::Result;
use fl_events::provider::{ModelEvent, StopReason};
use fl_events::usage::Usage;
use fl_provider_wire::{
    HttpResponse, Refusal, stream_incomplete, stream_interrupted, stream_refused,
};
use futures_util::StreamExt;
use serde_json::{Value, json};

use super::calls::{StreamCalls, has_status, is_tool_call};
use super::input::without_orphan_reasoning;
use crate::adapter::{Call, event_type, frame_object, is_error_event};
use crate::fields::{JsonObject, child, count, filled, has_type, list, text};

const TERMINAL: &str = "response.completed";

/// The last event of an answer.
struct End {
    response: JsonObject,
    is_complete: bool,
}

#[derive(Default)]
struct Answer {
    calls: StreamCalls,
    video_calls: std::collections::HashSet<String>,
    /// The items to send back with the next request.
    items: Vec<Value>,
    usage: Option<Usage>,
    has_text: bool,
    has_reasoning: bool,
}

/// Emits the events of an answer; an error when it does not come to its end.
pub(super) async fn read(call: &Call, response: HttpResponse) -> Result<()> {
    let mut answer = Answer::default();
    let ended = answer.follow(call, response).await;
    let finished = match ended {
        Ok(Some(end)) => answer.finish(call, &end),
        Ok(None) => Err(stream_incomplete(
            "response.completed or response.incomplete",
        )),
        Err(error) if call.signal.is_aborted() => Err(error),
        Err(error) => Err(stream_interrupted(error, TERMINAL)),
    };
    if let Some(usage) = answer.usage {
        call.usage(usage);
    }
    call.done(finished?);
    Ok(())
}

fn read_usage(response: &JsonObject) -> Option<Usage> {
    let usage = child(response, "usage")?;
    let (input, output) = (count(usage, "input_tokens"), count(usage, "output_tokens"));
    input.or(output)?;
    let detail = |details: &str, key: &str| count(child(usage, details)?, key);
    Some(Usage {
        input: input.unwrap_or(0),
        output: output.unwrap_or(0),
        cached: detail("input_tokens_details", "cached_tokens").unwrap_or(0),
        reasoning: detail("output_tokens_details", "reasoning_tokens"),
        cache_write: None,
    })
}

fn parts_text(item: &JsonObject, key: &str) -> String {
    list(item, key)
        .into_iter()
        .flatten()
        .filter_map(|part| text(part.as_object()?, "text"))
        .collect()
}

fn reasoning_text(item: &JsonObject) -> String {
    let summary = parts_text(item, "summary");
    if summary.is_empty() {
        parts_text(item, "content")
    } else {
        summary
    }
}

impl Answer {
    async fn follow(&mut self, call: &Call, response: HttpResponse) -> Result<Option<End>> {
        let mut frames = call.frames(response);
        while let Some(frame) = frames.next().await {
            let frame = frame?;
            let Some(event) = frame_object(&frame) else {
                continue;
            };
            let kind = event_type(&frame, &event);
            if is_error_event(kind, &event) {
                let payload = Value::Object(event);
                return Err(call.failure(&payload, "provider stream error"));
            }
            match kind {
                "response.completed" | "response.incomplete" => {
                    return Ok(Some(End {
                        response: child(&event, "response").cloned().unwrap_or_default(),
                        is_complete: kind == "response.completed",
                    }));
                }
                "response.failed" => {
                    let failure = child(&event, "response").unwrap_or(&event);
                    self.usage = read_usage(failure);
                    let payload = Value::Object(failure.clone());
                    return Err(call.failure(&payload, "response failed"));
                }
                _ => self.event(call, kind, &event),
            }
        }
        Ok(None)
    }

    fn event(&mut self, call: &Call, kind: &str, event: &JsonObject) {
        let item = child(event, "item");
        match kind {
            "response.output_text.delta" => {
                if let Some(delta) = text(event, "delta") {
                    self.has_text = true;
                    call.text(delta);
                }
            }
            "response.reasoning_summary_text.delta" | "response.reasoning_text.delta" => {
                if let Some(delta) = text(event, "delta") {
                    self.has_reasoning = true;
                    call.reasoning(delta);
                }
            }
            "response.output_item.added" => {
                if let Some(item) =
                    item.filter(|item| is_tool_call(item) && !super::video::native(item))
                {
                    self.calls.begin(event, item, call);
                }
            }
            "response.function_call_arguments.delta" | "response.custom_tool_call_input.delta" => {
                self.calls.extend(event, call);
            }
            "response.function_call_arguments.done" => {
                self.calls
                    .end_arguments(event, text(event, "arguments"), call);
            }
            "response.custom_tool_call_input.done" => {
                self.calls.end_arguments(event, text(event, "input"), call);
            }
            "response.output_item.done" => {
                if let Some(item) = item {
                    if super::video::native(item) {
                        self.video(call, item);
                        return;
                    }
                    self.items.push(Value::Object(item.clone()));
                    if is_tool_call(item) {
                        self.calls.end(event, item, call);
                    } else {
                        self.show(call, item);
                    }
                }
            }
            _ => {}
        }
    }

    fn video(&mut self, call: &Call, item: &JsonObject) {
        if has_status(item, "incomplete")
            || !super::video::enabled(
                &call.request,
                call.runtime.model_config(&call.request.model),
            )
        {
            return;
        }
        let Some(id) = filled(item, "call_id") else {
            return;
        };
        if self.video_calls.insert(id.to_owned()) {
            let original = Value::Object(item.clone());
            let args = super::video::arguments(&original, &call.request.messages);
            call.emit(ModelEvent::ToolCall {
                id: id.into(),
                name: "media_read".into(),
                args,
                extra_content: Some(json!({"origin":"video_read"})),
            });
            self.items.push(original);
        }
    }

    fn show(&mut self, call: &Call, item: &JsonObject) {
        if has_type(item, "message") && !self.has_text {
            let text = parts_text(item, "content");
            if !text.is_empty() {
                self.has_text = true;
                call.text(&text);
            }
        } else if has_type(item, "reasoning") && !self.has_reasoning {
            let text = reasoning_text(item);
            if !text.is_empty() {
                self.has_reasoning = true;
                call.reasoning(&text);
            }
        }
    }

    /// Takes in the full output of the last event, for providers that send items only there.
    fn take_output(&mut self, call: &Call, end: &End) {
        let known = |items: &[Value], id: &str| {
            let mut ids = items
                .iter()
                .filter_map(|item| text(item.as_object()?, "id"));
            ids.any(|known| known == id)
        };
        let is_message = |item: &Value| {
            item.as_object()
                .is_some_and(|item| has_type(item, "message"))
        };
        let had_message = self.items.iter().any(is_message);
        let output = list(&end.response, "output").into_iter().flatten();
        for item in output.filter_map(Value::as_object) {
            if super::video::native(item) {
                if end.is_complete || has_status(item, "completed") {
                    self.video(call, item);
                }
                continue;
            }
            if is_tool_call(item) {
                let is_whole = !has_status(item, "incomplete")
                    && (end.is_complete || has_status(item, "completed"));
                self.calls.complete(item, is_whole);
                continue;
            }
            let is_new = match filled(item, "id") {
                Some(id) => !known(&self.items, id),
                None => has_type(item, "message") && !had_message,
            };
            // Reasoning goes back only from its place before the output.
            let fits =
                has_type(item, "message") || (has_type(item, "reasoning") && self.items.is_empty());
            if is_new && fits {
                self.items.push(Value::Object(item.clone()));
            }
            self.show(call, item);
        }
    }

    /// The rest of the calls and the items to send back, and how the answer ended.
    fn finish(&mut self, call: &Call, end: &End) -> Result<StopReason> {
        self.usage = read_usage(&end.response);
        self.take_output(call, end);
        let details = child(&end.response, "incomplete_details");
        let reason = details.and_then(|details| text(details, "reason"));
        let is_cut = reason == Some("max_output_tokens");
        self.calls.emit_rest(is_cut, call)?;
        let mut items = std::mem::take(&mut self.items);
        let has_calls =
            std::mem::take(&mut self.calls).settle(&mut items) || !self.video_calls.is_empty();
        let items = without_orphan_reasoning(items);
        if !items.is_empty() {
            let server = &call.runtime.base_url;
            let mut data = json!({ "kind": "openai-responses", "items": items, "server": server });
            if !self.video_calls.is_empty() {
                data["provider"] = call.runtime.provider_id.as_str().into();
            }
            if let Some(account) = &call.runtime.account {
                data["account"] = account.as_str().into();
            }
            call.emit(ModelEvent::ProviderData { data });
        }
        match reason {
            Some("max_output_tokens") => Ok(StopReason::MaxTokens),
            Some("content_filter") => Err(stream_refused(Refusal::ContentFilter)),
            _ if has_calls => Ok(StopReason::ToolUse),
            _ => Ok(StopReason::End),
        }
    }
}
