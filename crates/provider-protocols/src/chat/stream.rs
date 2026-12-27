//! The answer of a chat completion as events.

use fl_base::json::parse;
use fl_base::strings::trim;
use fl_base::{Error, Result};
use fl_events::provider::{ModelEvent, ReportedUsage, ResponseStatus, StopReason};
use fl_events::usage::Usage;
use fl_provider_wire::{
    HttpResponse, ProviderError, read_stream_failure, stream_incomplete, stream_interrupted,
};
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::{Value, json};

use super::calls::{KnownTools, PendingCalls};
use super::chunk::{Choice, Chunk, Delta};
use super::details::{details_text, merge_details};
use super::receipt::{Receipt, label, sanitized};
use super::think::ThinkTags;
use crate::adapter::Call;
use crate::compat::{is_open_router, model_compat};
use crate::fields::JsonObject;

const TERMINAL: &str = "[DONE]";
const KNOWN_DELTAS: [&str; 8] = [
    "role",
    "content",
    "reasoning_content",
    "reasoning",
    "reasoning_text",
    "reasoning_details",
    "refusal",
    "tool_calls",
];

/// How a finish reason ends the answer; nothing for one that is not known.
fn stop_reason(finish: &str) -> Option<Result<StopReason, &'static str>> {
    Some(match finish {
        "stop" => Ok(StopReason::End),
        "length" => Ok(StopReason::MaxTokens),
        "tool_calls" | "function_call" => Ok(StopReason::ToolUse),
        "content_filter" => Err("content_filter"),
        "refusal" => Err("refusal"),
        _ => return None,
    })
}

struct Answer<'a> {
    call: &'a Call,
    receipt: Receipt,
    tools: KnownTools<'a>,
    calls: PendingCalls,
    last_call: Option<usize>,
    details: Vec<Value>,
    finish: Option<String>,
    usage: Option<Usage>,
    /// The model wrote something a person can see.
    is_visible: bool,
    think: ThinkTags,
    /// The first thing that was passed over as unknown. It names the fault of an answer that
    /// stays empty, such as one of another protocol.
    skipped: Option<&'static str>,
}

/// Emits the events of an answer. An error follows a receipt that says how far the answer came.
pub(super) async fn read(call: &Call, response: HttpResponse, started: i64) -> Result<()> {
    let mut answer = Answer {
        call,
        receipt: Receipt::new(&response, &call.runtime, started),
        tools: KnownTools::new(&call.request),
        calls: PendingCalls::default(),
        last_call: None,
        details: Vec::new(),
        finish: None,
        usage: None,
        is_visible: false,
        skipped: None,
        think: ThinkTags::new(
            model_compat(call.runtime.model_config(&call.request.model), |compat| {
                compat.think_tags
            }) == Some(true),
        ),
    };
    let ended = match answer.follow(response).await {
        Ok(()) => answer.finish(),
        Err(error) => Err(error),
    };
    // Tokens are paid for whether the answer is usable or not.
    if let Some(usage) = answer.usage {
        call.usage(usage);
    }
    let error = match ended {
        Ok(reason) => {
            let response = answer
                .receipt
                .snapshot(reason.as_str(), ResponseStatus::Complete);
            call.emit(ModelEvent::Done {
                reason,
                response: Some(Box::new(response)),
            });
            return Ok(());
        }
        Err(error) => error,
    };
    let receipt = |error: &Error| ProviderError::of(error)?.response.clone();
    let (error, response) = match receipt(&error) {
        Some(response) => (error, Some(response)),
        None if call.signal.is_aborted() => return Err(error),
        None => {
            let cause = stream_interrupted(error, TERMINAL);
            let error = answer.receipt.failure("incomplete", Some(cause));
            let response = receipt(&error);
            (error, response)
        }
    };
    if let Some(response) = response {
        call.emit(ModelEvent::Response { response });
    }
    Err(error)
}

impl Answer<'_> {
    async fn follow(&mut self, response: HttpResponse) -> Result<()> {
        let mut frames = self.call.frames(response);
        while let Some(frame) = frames.next().await {
            let frame = frame?;
            self.receipt.evidence.frames += 1;
            if frame.data == TERMINAL {
                self.receipt.evidence.terminal = true;
                return Ok(());
            }
            let raw = parse(&frame.data).map_err(|_| self.invalid("malformed_json"))?;
            let fields = raw.as_object();
            let chunk = fields.and_then(|_| Chunk::deserialize(&raw).ok());
            let (Some(fields), Some(chunk)) = (fields, chunk) else {
                return Err(self.invalid("invalid_chunk"));
            };
            self.chunk(fields, chunk)?;
        }
        // Some compatible servers close the connection after the reason without the last mark.
        if self.finish.is_some() {
            return Ok(());
        }
        Err(stream_incomplete(TERMINAL))
    }

    fn invalid(&mut self, outcome: &str) -> Error {
        self.receipt.evidence.invalid_frames += 1;
        self.receipt.fail(outcome)
    }

    fn unsupported(&mut self, outcome: &str) -> Error {
        self.receipt.evidence.unsupported_frames += 1;
        self.receipt.fail(outcome)
    }

    fn skip(&mut self, outcome: &'static str) {
        self.receipt.evidence.unsupported_frames += 1;
        self.skipped.get_or_insert(outcome);
    }

    fn reported(&self, error: &Value) -> Error {
        let runtime = &self.call.runtime;
        let scope = runtime.quota_scope(&self.call.request);
        let failure = read_stream_failure(error, "provider returned a stream error", &scope);
        let cause = failure.error(sanitized(&failure.message, runtime));
        self.receipt.failure("provider_error", Some(cause))
    }

    fn chunk(&mut self, raw: &JsonObject, chunk: Chunk) -> Result<()> {
        if let Some(error) = &chunk.error {
            return Err(self.reported(error));
        }
        if let Some(usage) = chunk.usage.as_ref().and_then(|usage| usage.read()) {
            self.usage = Some(usage);
            self.receipt.evidence.usage = ReportedUsage::Reported;
        }
        let is_known = chunk.usage.is_some() || chunk.choices.is_some();
        let choice = chunk.choices.and_then(|choices| choices.into_iter().next());
        let Some(choice) = choice else {
            if !is_known {
                // Servers send notes of their own, such as a cost, between the pieces.
                self.skip("unsupported_chunk");
            }
            return Ok(());
        };
        self.choice(&raw["choices"][0], choice)
    }

    fn choice(&mut self, raw: &Value, choice: Choice) -> Result<()> {
        if raw.get("message").is_some() {
            return Err(self.unsupported("unsupported_choice"));
        }
        if let Some(finish) = choice.finish_reason.filter(|finish| !finish.is_empty()) {
            let shown = label(&finish, &self.call.runtime);
            self.receipt.evidence.original_finish_reason = Some(shown);
            if stop_reason(&finish).is_none() {
                return Err(self.receipt.fail("unknown_finish_reason"));
            }
            self.finish = Some(finish);
        }
        match (choice.delta, raw["delta"].as_object()) {
            (Some(delta), Some(raw)) => self.delta(raw, delta),
            _ => Ok(()),
        }
    }

    fn delta(&mut self, raw: &JsonObject, delta: Delta) -> Result<()> {
        // Some providers send an empty call of the older kind with every chunk.
        let old_call = delta.function_call.as_ref();
        let has_old_call =
            old_call.is_some_and(|call| call.filled_name().or(call.filled_arguments()).is_some());
        let has_known = KNOWN_DELTAS.iter().any(|key| raw.contains_key(*key));
        let has_unknown = raw.keys().any(|key| key != "function_call");
        if has_old_call {
            return Err(self.unsupported("unsupported_delta"));
        }
        if has_unknown && !has_known {
            self.skip("unsupported_delta");
        }
        if delta.refusal.is_some_and(|refusal| !refusal.is_empty()) {
            return Err(self.receipt.fail("refusal"));
        }
        let pieces = delta.reasoning_details.unwrap_or_default();
        merge_details(&mut self.details, &pieces);
        // The same text can come in several fields.
        let reasoning = [
            delta.reasoning_content,
            delta.reasoning,
            delta.reasoning_text,
        ]
        .into_iter()
        .flatten()
        .find(|text| !text.is_empty())
        .unwrap_or_else(|| details_text(&pieces));
        self.reasoning(&reasoning);
        let content = delta
            .content
            .map(|content| content.into_text())
            .unwrap_or_default();
        let (thought, text) = self.think.split(content);
        self.reasoning(&thought);
        self.text(&text);
        for piece in delta.tool_calls.into_iter().flatten() {
            let slot = self
                .calls
                .add(piece, self.last_call, &self.tools, self.call);
            self.last_call = Some(slot);
        }
        Ok(())
    }

    fn reasoning(&mut self, reasoning: &str) {
        if !reasoning.is_empty() {
            self.receipt.evidence.reasoning_bytes += reasoning.len() as u64;
            self.call.reasoning(reasoning);
        }
    }

    fn text(&mut self, text: &str) {
        if !text.is_empty() {
            self.is_visible |= !trim(text).is_empty();
            self.receipt.evidence.text_bytes += text.len() as u64;
            self.call.text(text);
        }
    }

    /// The calls and the details to send back, and how the answer ended.
    fn finish(&mut self) -> Result<StopReason> {
        let (thought, text) = self.think.rest();
        self.reasoning(&thought);
        self.text(&text);
        let has_calls = !self.calls.is_empty();
        // Compatible providers may leave the finish reason out even with an explicit [DONE].
        let finish = self.finish.as_deref().unwrap_or("stop");
        let reason = match stop_reason(finish) {
            Some(Ok(StopReason::End)) if has_calls => StopReason::ToolUse,
            Some(Ok(reason)) => reason,
            Some(Err(refusal)) => return Err(self.receipt.fail(refusal)),
            None => return Err(self.receipt.fail("unknown_finish_reason")),
        };
        let is_cut = reason == StopReason::MaxTokens;
        let calls = std::mem::take(&mut self.calls)
            .finish(is_cut, &self.tools)
            .map_err(|outcome| self.receipt.fail(outcome))?;
        self.receipt.evidence.tool_calls = calls.len() as u64;
        if calls.is_empty() {
            let outcome = match reason {
                StopReason::ToolUse => Some("missing_tool_call"),
                StopReason::MaxTokens => None,
                StopReason::End if self.is_visible => None,
                StopReason::End if self.receipt.evidence.reasoning_bytes > 0 => {
                    Some("reasoning_only")
                }
                StopReason::End => Some("empty_completion"),
            };
            if let Some(outcome) = outcome {
                return Err(self.receipt.fail(self.skipped.unwrap_or(outcome)));
            }
        }
        for event in calls {
            self.call.emit(event);
        }
        if is_open_router(&self.call.runtime) && !self.details.is_empty() {
            self.call.emit(ModelEvent::ProviderData {
                data: json!({ "kind": "openrouter", "details": self.details }),
            });
        }
        Ok(reason)
    }
}
