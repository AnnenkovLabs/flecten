//! Lifecycle evidence of an event, without prompts, model text, tool arguments or tool output.

use fl_base::utf16;
use fl_events::event::{Event, EventKind};
use serde_json::{Value, json};

use crate::value::merge;

/// The fields of an event that may be kept.
pub fn operational_data(event: &Event) -> Value {
    match &event.kind {
        EventKind::WorkerEvent { event } | EventKind::SubagentEvent { event, .. } => json!({
            "type": event.name(),
            "sessionId": event.session_id,
            "data": operational_data(event),
        }),
        EventKind::ContextSummaryFailed { stage, reason } => {
            json!({ "stage": stage, "reason": reason })
        }
        EventKind::UsageUnavailable {
            purpose,
            provider,
            model,
        } => {
            let mut data = json!({});
            merge(
                &mut data,
                json!({ "provider": provider, "model": model, "purpose": purpose }),
            );
            data["status"] = "unavailable".into();
            data
        }
        EventKind::TaskBudget { budget } | EventKind::Budget { budget } => json!(budget),
        EventKind::ProviderResponse { response } => json!(response),
        EventKind::ProviderRetry {
            kind,
            attempt,
            delay_ms,
            until,
            reason,
        } => json!({
            "kind": kind,
            "attempt": attempt,
            "delayMs": delay_ms,
            "until": until,
            "reason": reason,
        }),
        EventKind::TurnStarted { turn } => json!({ "turn": turn }),
        EventKind::TurnFinished { turn, reason } => json!({ "turn": turn, "reason": reason }),
        EventKind::MessageFinished(message) => json!({
            "textCharacters": utf16::len(&message.text),
            "reasoningCharacters": utf16::len(&message.reasoning),
            "toolCalls": message.tool_calls.len(),
        }),
        EventKind::ToolFinished { call, result } => {
            let mut data = json!({ "tool": call.name, "ok": result.ok });
            merge(
                &mut data,
                json!({ "durationMs": result.duration_ms.map(crate::value::number) }),
            );
            data
        }
        EventKind::SessionFinished { result } => json!({
            "reason": result.stop_reason,
            "turns": result.turns,
            "usage": result.usage,
        }),
        EventKind::ContextUsage {
            used,
            window,
            reserve,
            source,
        } => {
            json!({ "used": used, "window": window, "reserve": reserve, "source": source })
        }
        EventKind::Usage {
            usage,
            purpose,
            provider,
            model,
            ..
        } => {
            let mut data = json!({ "usage": usage });
            merge(
                &mut data,
                json!({ "provider": provider, "model": model, "purpose": purpose }),
            );
            data
        }
        _ => json!({}),
    }
}

/// Whether an event is too frequent and too private to be kept at all.
pub fn transient_diagnostic(event: &Event) -> bool {
    match &event.kind {
        EventKind::WorkerEvent { event } | EventKind::SubagentEvent { event, .. } => {
            transient_diagnostic(event)
        }
        EventKind::MessageDelta { .. }
        | EventKind::ReasoningDelta { .. }
        | EventKind::ToolCallProgress { .. } => true,
        _ => false,
    }
}
