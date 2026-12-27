//! The answer of the Gemini API as events.

use fl_base::Result;
use fl_events::provider::{ModelEvent, StopReason};
use fl_events::usage::Usage;
use fl_provider_wire::{
    FailureKind, HttpResponse, OutputIssue, Refusal, output_error, stream_blocked, stream_error,
    stream_incomplete, stream_interrupted, stream_refused, tool_argument_object,
};
use futures_util::StreamExt;
use serde_json::{Value, json};

use super::contents::own_id;
use crate::adapter::{Call, frame_object};
use crate::fields::{JsonObject, child, count, filled, list, object, text};

const TERMINAL: &str = "finishReason";

#[derive(Default)]
struct Answer {
    /// The answer as it goes back with the next request.
    parts: Vec<Value>,
    calls: Vec<ModelEvent>,
    input: Option<u64>,
    output: Option<u64>,
    thoughts: Option<u64>,
    cached: Option<u64>,
    finish: Option<String>,
}

/// Emits the events of an answer; an error when it does not come to its end.
pub(super) async fn read(call: &Call, response: HttpResponse) -> Result<()> {
    let mut answer = Answer::default();
    let ended = match answer.follow(call, response).await {
        Ok(()) if answer.finish.is_none() => Err(stream_incomplete(TERMINAL)),
        Err(error) if !call.signal.is_aborted() => Err(stream_interrupted(error, TERMINAL)),
        ended => ended,
    };
    if ended.is_ok() {
        answer.emit_whole(call);
    }
    if let Some(usage) = answer.usage() {
        call.usage(usage);
    }
    ended?;
    call.done(answer.stop_reason()?);
    Ok(())
}

fn is_thought(part: &JsonObject) -> bool {
    part.get("thought") == Some(&Value::Bool(true))
}

impl Answer {
    async fn follow(&mut self, call: &Call, response: HttpResponse) -> Result<()> {
        let mut frames = call.frames(response);
        while let Some(frame) = frames.next().await {
            let frame = frame?;
            let Some(chunk) = frame_object(&frame) else {
                continue;
            };
            if chunk.get("error").is_some_and(|error| !error.is_null()) {
                let payload = Value::Object(chunk);
                return Err(call.failure(&payload, "provider stream error"));
            }
            let feedback = child(&chunk, "promptFeedback");
            if let Some(reason) = feedback.and_then(|feedback| filled(feedback, "blockReason")) {
                return Err(stream_blocked(&format!(
                    "Gemini blocked the request: {reason}"
                )));
            }
            self.count(child(&chunk, "usageMetadata"));
            let candidates = list(&chunk, "candidates").into_iter().flatten();
            for candidate in candidates.filter_map(Value::as_object) {
                if let Some(reason) = filled(candidate, "finishReason") {
                    self.finish = Some(reason.to_owned());
                }
                let content = child(candidate, "content");
                let parts = content.and_then(|content| list(content, "parts"));
                for part in parts.into_iter().flatten().filter_map(Value::as_object) {
                    self.part(call, part.clone())?;
                }
            }
        }
        Ok(())
    }

    /// Later counts replace the earlier ones.
    fn count(&mut self, usage: Option<&JsonObject>) {
        let Some(usage) = usage else { return };
        let read = |key: &str, known: Option<u64>| count(usage, key).or(known);
        self.input = read("promptTokenCount", self.input);
        self.output = read("candidatesTokenCount", self.output);
        self.thoughts = read("thoughtsTokenCount", self.thoughts);
        self.cached = read("cachedContentTokenCount", self.cached);
    }

    fn part(&mut self, call: &Call, mut part: JsonObject) -> Result<()> {
        if let Some(text) = filled(&part, "text") {
            if is_thought(&part) {
                call.reasoning(text);
            } else {
                call.text(text);
            }
        }
        let signature = text(&part, "thoughtSignature").map(str::to_owned);
        if let Some(Value::Object(function)) = part.get_mut("functionCall")
            && let Some(name) = filled(function, "name").map(str::to_owned)
        {
            let args = function.get("args").filter(|args| !args.is_null()).cloned();
            let args = tool_argument_object(args.unwrap_or_else(|| json!({})))?;
            function.insert("args".into(), args.clone().into());
            let number = self.calls.len() as u64;
            let id = filled(function, "id").map_or_else(|| own_id(number), str::to_owned);
            call.progress(number, Some(&name), None);
            self.calls.push(ModelEvent::ToolCall {
                id,
                name,
                args: args.into(),
                extra_content: signature.map(|text| json!({ "thoughtSignature": text })),
            });
        }
        self.keep(part);
        Ok(())
    }

    /// Adds a part to the answer that goes back. Pieces of one text become one part, and a
    /// signature stays with the part it signs.
    fn keep(&mut self, mut part: JsonObject) {
        let signature = filled(&part, "thoughtSignature").map(str::to_owned);
        let last = self.parts.last_mut().and_then(Value::as_object_mut);
        let last = last.filter(|last| !last.contains_key("functionCall"));
        if let Some(function) = part
            .shift_remove("functionCall")
            .filter(|call| !call.is_null())
        {
            let mut kept = object(json!({ "functionCall": function }));
            if let Some(signature) = signature {
                kept.insert("thoughtSignature".into(), signature.into());
            }
            self.parts.push(kept.into());
            return;
        }
        let piece = text(&part, "text").unwrap_or_default().to_owned();
        if !piece.is_empty() {
            let same = last.filter(|last| {
                text(last, "text").is_some() && is_thought(last) == is_thought(&part)
            });
            let Some(last) = same else {
                self.parts.push(part.into());
                return;
            };
            let whole = format!("{}{piece}", text(last, "text").unwrap_or_default());
            last.insert("text".into(), whole.into());
            if let Some(signature) = signature {
                last.insert("thoughtSignature".into(), signature.into());
            }
            return;
        }
        let Some(signature) = signature else { return };
        let thought = part.get("thought").and_then(Value::as_bool);
        let signed = last.filter(|last| {
            filled(last, "thoughtSignature").is_none()
                || thought.is_none_or(|thought| thought == is_thought(last))
        });
        if let Some(last) = signed {
            last.insert("thoughtSignature".into(), signature.into());
            return;
        }
        let mut kept = JsonObject::new();
        if let Some(thought) = thought {
            kept.insert("thought".into(), thought.into());
        }
        kept.insert("text".into(), "".into());
        kept.insert("thoughtSignature".into(), signature.into());
        self.parts.push(kept.into());
    }

    fn emit_whole(&mut self, call: &Call) {
        for event in &self.calls {
            call.emit(event.clone());
        }
        let parts = std::mem::take(&mut self.parts);
        if !parts.is_empty() {
            call.emit(ModelEvent::ProviderData {
                data: json!({ "kind": "gemini", "parts": parts }),
            });
        }
    }

    /// Thoughts are billed as output.
    fn usage(&self) -> Option<Usage> {
        let input = self.input.unwrap_or(0);
        let output = self.output.unwrap_or(0) + self.thoughts.unwrap_or(0);
        (input > 0 || output > 0).then(|| Usage {
            input,
            output,
            cached: self.cached.unwrap_or(0),
            reasoning: self.thoughts,
            cache_write: None,
        })
    }

    fn stop_reason(&self) -> Result<StopReason> {
        let finish = self.finish.as_deref().unwrap_or_default();
        let broken = |issue| {
            Err(output_error(
                issue,
                Some(format!("Gemini stopped with {finish}")),
            ))
        };
        match finish {
            "MALFORMED_FUNCTION_CALL" => broken(OutputIssue::IncompleteToolArguments),
            "UNEXPECTED_TOOL_CALL" => broken(OutputIssue::UnknownToolCall),
            "MAX_TOKENS" => Ok(StopReason::MaxTokens),
            "SAFETY" => Err(stream_refused(Refusal::Safety)),
            "RECITATION" | "BLOCKLIST" | "PROHIBITED_CONTENT" | "SPII" => {
                Err(stream_refused(Refusal::ContentFilter))
            }
            "STOP" | "FINISH_REASON_UNSPECIFIED" | "" if !self.calls.is_empty() => {
                Ok(StopReason::ToolUse)
            }
            "STOP" | "FINISH_REASON_UNSPECIFIED" | "" => Ok(StopReason::End),
            // `OTHER`, `LANGUAGE` and newer reasons leave the answer unfinished.
            _ => Err(stream_error(
                FailureKind::Unknown,
                format!("provider stream stopped: finish reason: {finish}"),
            )),
        }
    }
}
