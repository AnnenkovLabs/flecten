//! One question to a model, with as many tool calls as it needs to answer.

use std::sync::Arc;

use fl_base::strings::trim;
use fl_base::{Abort, Code, Error, Result, codes, utf16};
use fl_context::tool_message;
use fl_events::message::AssistantMessage;
use fl_events::provider::{
    ModelEvent, ModelRequest, StopReason, StructuredOutputFormat, ToolChoice, ToolSchema,
    response_of_error,
};
use fl_events::{Message, ToolCall};
use fl_ports::ModelStream;
use fl_proto_services::twin::{TwinTraceKind, TwinTraceStatus, TwinUsage};
use fl_provider_wire::{Origin, ProviderError};
use fl_text::{Repetition, RepetitionChannel, RepetitionGuard, describe_repetition};
use fl_tool_exec::CommandRepeatTracker;
use futures_util::StreamExt;
use serde_json::Value;

use crate::answer::twin_answer;
use crate::target::TwinTarget;
use crate::toolkit::Toolkit;
use crate::trace::{Trace, step};
use crate::usage::Spending;

/// The answer went in circles and was cut there.
const REPETITION: Code = Code::new("twin_repetition");

/// Rounds of the same call before the model has to answer with what it has.
const LOOPS_BEFORE_ANSWER: u32 = 2;

/// Everything about a question but its text.
pub(crate) struct Inference<'a> {
    pub target: &'a TwinTarget,
    pub system: &'a str,
    pub format: StructuredOutputFormat,
    /// Without it the model can only answer.
    pub toolkit: Option<&'a Toolkit>,
    pub trace: &'a Trace,
    pub signal: &'a Abort,
}

/// One message of the model.
#[derive(Default)]
struct Reply {
    text: String,
    reasoning: String,
    provider_data: Option<Value>,
    calls: Vec<ToolCall>,
    is_complete: bool,
}

/// The request in progress and what it cost.
struct Dialog<'a> {
    ask: &'a Inference<'a>,
    history: Arc<Vec<Message>>,
    tools: Arc<Vec<ToolSchema>>,
    format: Option<StructuredOutputFormat>,
    spending: Spending,
    /// Provider and model that answer now.
    route: (String, String),
}

fn repeated(found: &Repetition, channel: RepetitionChannel) -> Error {
    Error::new(REPETITION, describe_repetition(found, channel))
}

/// Whether the service refused the request itself, as one without structured output does.
fn is_refused_format(error: &Error) -> bool {
    ProviderError::of(error).is_some_and(|error| {
        matches!(error.origin, Origin::Transport(_)) && matches!(error.status, Some(400 | 422))
    })
}

impl Inference<'_> {
    /// Asks and reads the answer as JSON. An error has a `TwinFailure` with what it cost.
    pub async fn ask(&self, data: String) -> Result<(Value, TwinUsage)> {
        let tools = self.toolkit.map(Toolkit::specs).unwrap_or_default();
        let model = &self.target.model;
        let mut dialog = Dialog {
            ask: self,
            history: Arc::new(vec![Message::user(data)]),
            tools: Arc::new(tools),
            format: Some(self.format.clone()),
            spending: Spending::default(),
            route: (model.provider_id.clone(), model.model.clone()),
        };
        match dialog.run().await {
            Ok(value) => Ok((value, dialog.spending.view())),
            Err(error) => {
                if let Some(response) = response_of_error(&error) {
                    dialog.spending.receipt(&response);
                }
                let is_loop = error.code == REPETITION;
                Err(self.target.failure(error, dialog.spending.view(), is_loop))
            }
        }
    }
}

impl Dialog<'_> {
    async fn run(&mut self) -> Result<Value> {
        let mut repeats = CommandRepeatTracker::default();
        let mut loops = 0;
        let mut turn = 0;
        loop {
            self.ask.signal.check()?;
            let toolkit = self.ask.toolkit.filter(|_| loops < LOOPS_BEFORE_ANSWER);
            let reply = self.reply(turn, toolkit.is_some()).await?;
            self.ask.signal.check()?;
            let Some(toolkit) = toolkit.filter(|_| !reply.calls.is_empty()) else {
                if !reply.is_complete {
                    return Err(Error::new(
                        codes::PROVIDER_FAILED,
                        "Twin response was incomplete. No candidates were saved.",
                    ));
                }
                return twin_answer(&reply.text);
            };
            let calls = reply.calls.clone();
            self.remember(Message::Assistant(AssistantMessage {
                working_language: None,
                content: reply.text,
                reasoning: reply.reasoning,
                tool_calls: reply.calls,
                provider_data: reply.provider_data,
            }));
            for call in calls {
                let mut result = toolkit.run(&call, self.ask.trace, self.ask.signal).await;
                if let Some(hit) = repeats.observe(&call, &result) {
                    let notices = [result.notice.take(), Some(hit.notice)];
                    let notices: Vec<String> = notices.into_iter().flatten().collect();
                    result.notice = Some(notices.join("\n\n"));
                    loops += 1;
                }
                self.remember(tool_message(&call, &result).into());
            }
            turn += 1;
        }
    }

    fn remember(&mut self, message: Message) {
        Arc::make_mut(&mut self.history).push(message);
    }

    /// One message, asked again without the answer format where the service does not know it.
    async fn reply(&mut self, turn: u64, with_tools: bool) -> Result<Reply> {
        let reply = match self.read(turn, with_tools).await {
            Err(error) if self.format.is_some() && is_refused_format(&error) => {
                self.format = None;
                self.spending.refused();
                self.read(turn, with_tools).await?
            }
            reply => reply?,
        };
        let reasoning = trim(&reply.reasoning);
        if !reasoning.is_empty() {
            let detail = utf16::head(reasoning, 180).to_owned();
            self.show_reasoning(turn, Some(detail), TwinTraceStatus::Done);
        }
        Ok(reply)
    }

    fn show_reasoning(&self, turn: u64, detail: Option<String>, status: TwinTraceStatus) {
        let id = format!("reasoning-{turn}");
        let label = "Analyzing reactions and patterns";
        (self.ask.trace)(step(TwinTraceKind::Reasoning, &id, label, detail, status));
    }

    fn stream(&mut self, with_tools: bool) -> ModelStream {
        let model = &self.ask.target.model;
        let request = ModelRequest {
            model: model.model.clone(),
            system: self.ask.system.to_owned(),
            messages: self.history.clone(),
            tools: if with_tools {
                self.tools.clone()
            } else {
                Arc::default()
            },
            tool_choice: with_tools.then_some(ToolChoice::Auto),
            response_format: self.format.clone(),
            max_tokens: model.max_output_tokens,
            reasoning: model.reasoning,
            variant: model.variant.clone(),
            ..ModelRequest::default()
        };
        self.spending.start();
        model
            .provider
            .stream(request, self.ask.signal.clone(), None)
    }

    async fn read(&mut self, turn: u64, with_tools: bool) -> Result<Reply> {
        let mut stream = self.stream(with_tools);
        let mut reply = Reply::default();
        let (mut text, mut reasoning) = (RepetitionGuard::default(), RepetitionGuard::default());
        let mut is_thinking = false;
        while let Some(event) = stream.next().await {
            match event? {
                ModelEvent::Text { delta } => {
                    reply.text.push_str(&delta);
                    if let Some(found) = text.push(&delta) {
                        return Err(repeated(&found, RepetitionChannel::Output));
                    }
                }
                ModelEvent::Reasoning { delta } => {
                    reply.reasoning.push_str(&delta);
                    if !is_thinking && !trim(&delta).is_empty() {
                        is_thinking = true;
                        self.show_reasoning(turn, None, TwinTraceStatus::Running);
                    }
                    if let Some(found) = reasoning.push(&delta) {
                        return Err(repeated(&found, RepetitionChannel::Reasoning));
                    }
                }
                ModelEvent::Usage {
                    provider,
                    model,
                    usage,
                    ..
                } => {
                    let provider = provider.as_deref().unwrap_or(&self.route.0);
                    let model = model.as_deref().unwrap_or(&self.route.1);
                    self.spending
                        .charge(self.ask.target, Some(provider), Some(model), &usage);
                }
                ModelEvent::Route {
                    provider, model, ..
                } => self.route = (provider, model),
                ModelEvent::Response { response } => self.spending.receipt(&response),
                ModelEvent::ProviderData { data } => reply.provider_data = Some(data),
                ModelEvent::ToolCall {
                    id,
                    name,
                    args,
                    extra_content,
                } => {
                    if !with_tools {
                        return Err(Error::new(
                            codes::PROVIDER_FAILED,
                            "Twin extraction cannot execute tools",
                        ));
                    }
                    reply.calls.push(ToolCall {
                        id,
                        name,
                        args,
                        extra_content,
                    });
                }
                ModelEvent::ToolCallProgress { .. } => {}
                ModelEvent::Done { reason, response } => {
                    if let Some(response) = response {
                        self.spending.receipt(&response);
                    }
                    reply.is_complete =
                        reason == StopReason::End || with_tools && reason == StopReason::ToolUse;
                }
            }
            self.ask.signal.check()?;
        }
        if let Some(found) = text.finish() {
            return Err(repeated(&found, RepetitionChannel::Output));
        }
        match reasoning.finish() {
            Some(found) => Err(repeated(&found, RepetitionChannel::Reasoning)),
            None => Ok(reply),
        }
    }
}
