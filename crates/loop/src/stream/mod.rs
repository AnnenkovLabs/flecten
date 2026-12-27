//! One request to the model and its answer.

mod frames;
mod idle;
mod presentation;
mod reading;
mod receipts;
mod request;

use std::sync::Arc;

use fl_agent_context::LoopOptions;
use fl_base::strings::trim;
use fl_base::{BoxFuture, Result};
use fl_events::event::RetryFailureKind;
use fl_events::event::{MessageDisplay, UsageSource};
use fl_events::message::WorkingLanguage;
use fl_events::provider::{StopReason, response_of_error};
use fl_events::{AssistantMessage, EventKind, Message, Usage};
use fl_ports::{EventSink, OnRateLimit, ProbeInput};
use fl_tool_exec::{SpeculativeReadDispatcher, ToolExecution};

use crate::parts::OpenModelStream;
use crate::recovery::Repair;
use frames::DeltaFrames;
use idle::IdleLimit;
use presentation::Presentation;
use reading::Reading;

pub(crate) use presentation::Channel;
pub use reading::FoundLoop;

/// What the attempts at one answer have in common.
#[derive(Debug, Clone, Default)]
pub struct AnswerProgress {
    /// What the run used so far; every receipt is added, also of an attempt that fails.
    pub usage: Usage,
    /// The last attempt showed a part of its answer.
    pub has_shown: bool,
    /// The part of the answer of a failed attempt that is still on screen.
    pub(crate) partial: Option<PartialAnswer>,
    /// The memory the events already told about.
    pub announced: Option<Message>,
}

/// An answer that did not arrive whole.
#[derive(Debug, Clone)]
pub(crate) struct PartialAnswer {
    pub message: AssistantMessage,
    /// The answer as the user reads it, when the run is translated.
    pub display: Option<MessageDisplay>,
}

/// One request.
pub struct AnswerRequest<'a> {
    pub options: &'a LoopOptions,
    pub open: &'a OpenModelStream,
    /// With it, reads start while the answer is still written.
    pub execution: Option<&'a ToolExecution>,
    pub repair: Option<Repair>,
}

/// The answer of a model.
pub struct Answer {
    pub message: AssistantMessage,
    pub stop: StopReason,
    /// The answer as the user reads it, when the run is translated.
    pub display: Option<MessageDisplay>,
    /// The model fell into a loop, and the answer was cut there.
    pub repetition: Option<FoundLoop>,
    /// The reads that started early.
    pub speculative: Option<Arc<SpeculativeReadDispatcher>>,
    /// The ids of the calls whose arguments were repaired.
    pub repaired: Vec<String>,
    /// Size of the request with its answer as the provider counted it, or zero.
    pub counted_tokens: u64,
}

/// Asks the model for the next answer to the history of `options`. The answer is not added to it;
/// memory that the request needs is.
pub fn stream_answer<'a>(
    call: AnswerRequest<'a>,
    progress: &'a mut AnswerProgress,
) -> BoxFuture<'a, Result<Answer>> {
    Box::pin(async move {
        let options = call.options;
        let base = &options.base;
        let frames = DeltaFrames::new(base.emit.clone());
        let emit = frames.sink();
        progress.has_shown = false;
        progress.partial = None;
        let repair = call.repair.as_ref();
        let prepared = request::prepare(options, repair, &mut progress.announced, &emit).await?;
        let speculative = call
            .execution
            .filter(|_| !repair.is_some_and(|repair| repair.single_step))
            .and_then(SpeculativeReadDispatcher::create);

        let signal = base.signal.child();
        let idle = Arc::new(IdleLimit::start());
        let presentation = Presentation::new(base.language.as_ref(), &base.signal, emit.clone());
        let mut reading = Reading::new(
            base.provider.model(),
            emit.clone(),
            idle.clone(),
            speculative.clone(),
            &presentation,
            &mut progress.usage,
        );
        let stream = (call.open)(
            base.provider.clone(),
            prepared.request.clone(),
            signal.clone(),
            base.tool_context.services.clone(),
            Some(rate_limit_notice(idle, emit.clone())),
        );
        let mut outcome = reading.read(stream).await;
        // Whatever still runs for this request has no reader any more.
        signal.cancel();
        let mut display = None;
        if let Ok(None) = outcome {
            let shown = presentation.finish(&reading.text, &reading.reasoning, &base.signal);
            match shown.await {
                Ok(shown) => display = shown,
                Err(error) => outcome = Err(error),
            }
        }
        if let Err(error) = &outcome {
            if let Some(speculative) = &speculative {
                speculative.cancel_all();
            }
            request::take_back(options, prepared.memory.as_ref());
            if let Some(response) =
                response_of_error(error).filter(|_| !reading.receipts.has_responses())
            {
                reading.receipts.record(Box::new(response));
            }
        }
        reading.receipts.report_missing_usage();
        presentation.cancel().await;
        frames.flush();
        progress.has_shown = frames.has_shown();
        if outcome.is_err() && !trim(&reading.text).is_empty() {
            progress.partial = Some(PartialAnswer {
                display: presentation.shown(),
                message: AssistantMessage {
                    working_language: base.language.as_ref().map(|_| WorkingLanguage::English),
                    content: std::mem::take(&mut reading.text),
                    reasoning: std::mem::take(&mut reading.reasoning),
                    tool_calls: Vec::new(),
                    provider_data: None,
                },
            });
        }
        let repetition = outcome?;

        let is_cut = repetition.is_some() || reading.stop == StopReason::MaxTokens;
        if let Some(speculative) = &speculative {
            match reading.calls.last() {
                _ if repetition.is_some() => speculative.cancel_all(),
                Some(cut) if is_cut => speculative.cancel(&cut.id),
                _ => {}
            }
        }
        let counted_tokens = reading.receipts.counted_tokens();
        // An answer that is dropped tells nothing about the next request.
        if counted_tokens > 0 && repetition.is_none() {
            let lasting = counted_tokens.saturating_sub(prepared.ephemeral_tokens);
            // The answer becomes the next message, so it is part of the count.
            let count = options.history.len() + 1;
            options.history.record_provider_tokens(lasting, count);
            emit(EventKind::ContextUsage {
                used: counted_tokens,
                window: base.limits.window,
                reserve: base.limits.reserve,
                source: UsageSource::Provider,
            });
        }
        probe(options, &reading, prepared.request);
        let (calls, repaired) = reading.take_calls(|call| base.tools.prepare(call).ok(), is_cut);
        Ok(Answer {
            stop: reading.stop,
            message: AssistantMessage {
                working_language: base.language.as_ref().map(|_| WorkingLanguage::English),
                content: reading.text,
                reasoning: reading.reasoning,
                tool_calls: calls,
                provider_data: reading.provider_data,
            },
            display,
            speculative: speculative.filter(|_| repetition.is_none()),
            repaired,
            repetition,
            counted_tokens,
        })
    })
}

fn rate_limit_notice(idle: Arc<IdleLimit>, emit: EventSink) -> OnRateLimit {
    Arc::new(move |attempt, delay| {
        idle.touch(delay);
        let delay_ms = delay.as_millis() as u64;
        emit(EventKind::ProviderRetry {
            kind: RetryFailureKind::RateLimit,
            attempt: u64::from(attempt),
            delay_ms,
            until: fl_base::time::now_ms() + delay_ms as i64,
            reason: "provider rate limit reset window".to_owned(),
        });
    })
}

/// Asks about the progress beside the run, while the provider still has the conversation cached.
fn probe(options: &LoopOptions, reading: &Reading<'_>, request: fl_events::provider::ModelRequest) {
    let (Some(probe), Some(usage)) = (&options.progress_probe, reading.receipts.last) else {
        return;
    };
    let is_working = reading.stop == StopReason::ToolUse && !reading.calls.is_empty();
    let is_exhausted = || {
        let exhausted = options.budget_exhausted.as_ref();
        exhausted.is_some_and(|exhausted| exhausted().is_some())
    };
    if !is_working || reading.receipts.was_routed || is_exhausted() {
        return;
    }
    let base = &options.base;
    probe(ProbeInput {
        request,
        provider: base.provider.clone(),
        services: base.tool_context.services.clone(),
        signal: base.signal.clone(),
        stop_signal: base.stop_signal.clone(),
        usage,
        emit: base.emit.clone(),
    });
}
