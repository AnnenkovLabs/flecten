//! The answer of the Messages API as events.

use fl_base::Result;
use fl_base::json::stringify;
use fl_events::provider::{ModelEvent, StopReason};
use fl_events::usage::Usage;
use fl_provider_wire::{
    HttpResponse, Refusal, stream_incomplete, stream_interrupted, stream_refused,
};
use futures_util::StreamExt;
use serde_json::{Value, json};

use super::blocks::{Block, Content, native_blocks, tool_uses};
use crate::adapter::{Call, event_type, frame_object, is_error_event};
use crate::fields::{JsonObject, child, count, text};

const TERMINAL: &str = "message_stop";

#[derive(Default)]
struct Answer {
    /// In the order in which they began.
    blocks: Vec<Block>,
    /// Calls in the order in which they ended, by the index of their block.
    ended: Vec<u64>,
    input: u64,
    output: u64,
    cached: u64,
    cache_write: Option<u64>,
    stop_reason: Option<String>,
    last_index: u64,
}

/// Emits the events of an answer; an error when it does not come to its end.
pub(super) async fn read(call: &Call, response: HttpResponse) -> Result<()> {
    let mut answer = Answer::default();
    let ended = answer.follow(call, response).await;
    let finished = match ended {
        Ok(true) => answer.finish(call),
        Ok(false) => Err(stream_incomplete(TERMINAL)),
        Err(error) if call.signal.is_aborted() => Err(error),
        Err(error) => Err(stream_interrupted(error, TERMINAL)),
    };
    if answer.input > 0 || answer.output > 0 {
        call.usage(Usage {
            input: answer.input,
            output: answer.output,
            cached: answer.cached,
            reasoning: None,
            cache_write: answer.cache_write,
        });
    }
    call.done(finished?);
    Ok(())
}

impl Answer {
    /// Reads until the last event. False when the stream ends without one.
    async fn follow(&mut self, call: &Call, response: HttpResponse) -> Result<bool> {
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
                "message_start" => {
                    let usage = child(&event, "message").and_then(|m| child(m, "usage"));
                    self.count(usage);
                }
                "content_block_start" => self.start(call, &event),
                "content_block_delta" => self.extend(call, &event),
                "content_block_stop" => {
                    let index = count(&event, "index").unwrap_or(self.last_index);
                    if !self.ended.contains(&index) {
                        self.ended.push(index);
                    }
                }
                "message_delta" => {
                    let reason = child(&event, "delta").and_then(|d| text(d, "stop_reason"));
                    if let Some(reason) = reason {
                        self.stop_reason = Some(reason.to_owned());
                    }
                    self.count(child(&event, "usage"));
                }
                TERMINAL => return Ok(true),
                _ => {}
            }
        }
        Ok(false)
    }

    /// Later counts replace the earlier ones. `input_tokens` leaves the cached part out.
    fn count(&mut self, usage: Option<&JsonObject>) {
        let Some(usage) = usage else { return };
        self.cached = count(usage, "cache_read_input_tokens").unwrap_or(self.cached);
        self.cache_write = count(usage, "cache_creation_input_tokens").or(self.cache_write);
        if let Some(fresh) = count(usage, "input_tokens") {
            let written = self.cache_write.unwrap_or(0);
            self.input = fresh.saturating_add(self.cached).saturating_add(written);
        }
        self.output = count(usage, "output_tokens").unwrap_or(self.output);
    }

    fn start(&mut self, call: &Call, event: &JsonObject) {
        let Some(block) = child(event, "content_block") else {
            return;
        };
        let index = count(event, "index").unwrap_or(self.blocks.len() as u64);
        self.last_index = index;
        let field = |key: &str| text(block, key).unwrap_or_default().to_owned();
        let content = match text(block, "type") {
            Some("text") => {
                let text = field("text");
                if !text.is_empty() {
                    call.text(&text);
                }
                Content::Text(text)
            }
            Some("thinking") => {
                let text = field("thinking");
                if !text.is_empty() {
                    call.reasoning(&text);
                }
                let signature = field("signature");
                Content::Thinking { text, signature }
            }
            Some("redacted_thinking") => Content::Redacted(field("data")),
            Some("tool_use") => {
                let arguments = match block.get("input") {
                    None | Some(Value::Null) => String::new(),
                    Some(Value::Object(input)) if input.is_empty() => String::new(),
                    Some(input) => stringify(input),
                };
                let name = field("name");
                if !name.is_empty() {
                    call.progress(index, Some(&name), None);
                }
                if !arguments.is_empty() {
                    call.progress(index, None, Some(&arguments));
                }
                let id = field("id");
                Content::Call {
                    id,
                    name,
                    arguments,
                }
            }
            _ => return,
        };
        self.blocks.retain(|block| block.index != index);
        self.blocks.push(Block { index, content });
    }

    fn extend(&mut self, call: &Call, event: &JsonObject) {
        let index = count(event, "index").unwrap_or(self.last_index);
        let Some(delta) = child(event, "delta") else {
            return;
        };
        let Some(block) = self.blocks.iter_mut().find(|block| block.index == index) else {
            return;
        };
        let piece =
            |kind: &str, key: &str| text(delta, key).filter(|_| text(delta, "type") == Some(kind));
        match &mut block.content {
            Content::Text(text) => {
                if let Some(piece) = piece("text_delta", "text") {
                    text.push_str(piece);
                    call.text(piece);
                }
            }
            Content::Thinking { text, signature } => {
                if let Some(piece) = piece("thinking_delta", "thinking") {
                    text.push_str(piece);
                    call.reasoning(piece);
                } else if let Some(piece) = piece("signature_delta", "signature") {
                    signature.push_str(piece);
                }
            }
            Content::Call { arguments, .. } => {
                if let Some(piece) = piece("input_json_delta", "partial_json") {
                    arguments.push_str(piece);
                    call.progress(index, None, Some(piece));
                }
            }
            Content::Redacted(_) => {}
        }
    }

    /// The calls and the blocks to send back, and how the answer ended.
    fn finish(&self, call: &Call) -> Result<StopReason> {
        let reason = self.stop_reason.as_deref();
        let is_cut = matches!(reason, Some("max_tokens" | "model_context_window_exceeded"));
        let calls = tool_uses(&self.blocks, &self.ended, is_cut)?;
        for tool in &calls {
            call.emit(ModelEvent::ToolCall {
                id: tool.id.to_owned(),
                name: tool.name.to_owned(),
                args: tool.input.clone().into(),
                extra_content: None,
            });
        }
        let has_calls = !calls.is_empty();
        let blocks = native_blocks(&self.blocks, calls);
        if !blocks.is_empty() {
            call.emit(ModelEvent::ProviderData {
                data: json!({
                    "kind": "anthropic",
                    "blocks": blocks,
                    "server": call.runtime.base_url,
                }),
            });
        }
        match reason {
            Some("refusal") => Err(stream_refused(Refusal::Refusal)),
            Some("content_filter") => Err(stream_refused(Refusal::ContentFilter)),
            _ if is_cut => Ok(StopReason::MaxTokens),
            Some("tool_use") => Ok(StopReason::ToolUse),
            _ if has_calls => Ok(StopReason::ToolUse),
            _ => Ok(StopReason::End),
        }
    }
}
