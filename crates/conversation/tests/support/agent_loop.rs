//! A loop with what a chat can see of one: requests, calls, messages for the running turn, the
//! check of a final answer, estimates, repeated calls, stops and limits.

use fl_base::Result;
use fl_events::event::RunRole;
use fl_events::event::{MessageFinished, NoticeApplied, SteerApplied};
use fl_events::message::{AssistantMessage, ToolMessage, UserMessage};
use fl_events::provider::{ModelEvent, ModelRequest};
use fl_events::tool::ToolCall;
use fl_events::{EventKind, Message, ToolResult, Usage};
use fl_ports::{
    DoneReport, LoopResult, LoopStop, ProbeInput, SteeringMessage, StuckKind, push_synthetic_notice,
};
use fl_session::AgentRun;
use futures_util::StreamExt;

/// Equal calls in a row that count as a circle.
const REPEATS: usize = 3;

pub async fn agent_loop(agent: AgentRun) -> Result<LoopResult> {
    let AgentRun {
        prompt, options, ..
    } = &agent;
    let (base, history) = (&options.base, &options.history);
    if options.resume.is_none() {
        history.push(Message::User(Box::new(UserMessage {
            content: prompt.clone(),
            images: Some(options.attachments.clone()).filter(|images| !images.is_empty()),
            memory_source: options.user_source.clone(),
            ..UserMessage::default()
        })));
    }
    let (mut turns, mut refused) = (0, 0);
    let mut repeated: Vec<ToolCall> = Vec::new();
    let end = |stop_reason, summary: String, turns| {
        let done = (stop_reason == LoopStop::Done).then(|| DoneReport {
            summary: summary.clone(),
            evidence: Vec::new(),
        });
        Ok(LoopResult {
            stop_reason,
            last_text: summary.clone(),
            summary,
            turns,
            usage: Usage::default(),
            done,
            messages: history.messages().to_vec(),
        })
    };
    let stopping = || {
        base.stop_signal
            .as_ref()
            .is_some_and(|stop| stop.is_aborted())
    };
    loop {
        base.signal.check()?;
        if let Some(reason) = options.budget_exhausted.as_ref().and_then(|limit| limit()) {
            return end(LoopStop::Budget, reason, turns);
        }
        if stopping() {
            return end(LoopStop::Stopped, String::new(), turns);
        }
        if options.max_turns > 0 && turns >= options.max_turns {
            return end(LoopStop::MaxTurns, "The turns are used up.".into(), turns);
        }
        take(&agent).await?;
        turns += 1;
        (base.emit)(EventKind::TurnStarted { turn: turns.into() });
        let mut answer = ask(&agent).await?;
        let summary = summary(&answer.content);
        let issue = summary
            .as_ref()
            .and_then(|_| options.completion_guard.as_ref()?());
        let shown = summary.clone().unwrap_or_else(|| answer.content.clone());
        if let Some(issue) = &issue {
            if base.role == Some(RunRole::Talker) {
                answer.content.clone_from(issue);
            }
            let reason = "completion_deferred".to_owned();
            (base.emit)(EventKind::MessageReset { reason });
        }
        let complete = (summary.is_some() && issue.is_none()).then_some(true);
        (base.emit)(EventKind::MessageFinished(Box::new(MessageFinished {
            text: if issue.is_none() {
                shown.clone()
            } else {
                String::new()
            },
            tool_calls: answer.tool_calls.clone(),
            summary: summary.filter(|_| issue.is_none()),
            complete,
            ..MessageFinished::default()
        })));
        let calls = answer.tool_calls.clone();
        history.push(Message::Assistant(answer));
        for call in &calls {
            repeated.retain(|known| known.name == call.name && known.args == call.args);
            repeated.push(call.clone());
            if repeated.len() == REPEATS
                && let Some(stuck) = &options.guards.on_stuck
            {
                (base.emit)(EventKind::GuardStuck);
                stuck(Some(StuckKind::ReadRepeat));
            }
            let result = if stopping() {
                ToolResult {
                    error: Some("The run was stopped.".into()),
                    ..ToolResult::default()
                }
            } else {
                run_call(&agent, call).await?
            };
            history.push(Message::Tool(ToolMessage {
                tool_call_id: call.id.clone(),
                name: call.name.clone(),
                content: result.error.unwrap_or(result.output),
                is_error: (!result.ok).then_some(true),
                ..ToolMessage::default()
            }));
        }
        if !calls.is_empty() {
            (base.emit)(EventKind::TurnFinished {
                turn: turns.into(),
                reason: "tool_use".to_owned(),
            });
        }
        if !calls.is_empty() || stopping() || take(&agent).await? {
            continue;
        }
        if complete.is_some() {
            return end(LoopStop::Done, shown, turns);
        }
        match issue {
            Some(issue)
                if base.role != Some(RunRole::Talker) && refused < options.continuations =>
            {
                refused += 1;
                let mut messages = Vec::new();
                push_synthetic_notice(&mut messages, &issue, &base.emit);
                messages
                    .into_iter()
                    .for_each(|message| history.push(message));
            }
            _ => return end(LoopStop::End, shown, turns),
        }
    }
}

/// The text of a final answer.
fn summary(content: &str) -> Option<String> {
    let (_, rest) = content.split_once("<summary>")?;
    Some(rest.split_once("</summary>")?.0.to_owned())
}

async fn ask(agent: &AgentRun) -> Result<AssistantMessage> {
    let base = &agent.options.base;
    let request = ModelRequest {
        system: base.system.to_string(),
        messages: agent.options.history.messages(),
        tools: std::sync::Arc::new(base.tools.specs()),
        max_tokens: base.max_tokens,
        reasoning: base.reasoning,
        prompt_cache_key: Some(base.tool_context.session_id.to_string()),
        ..ModelRequest::default()
    };
    let signal = base.signal.clone();
    let mut stream = base.provider.stream(request.clone(), signal, None);
    let mut answer = AssistantMessage::default();
    let mut receipt = None;
    while let Some(event) = stream.next().await {
        match event? {
            ModelEvent::Text { delta } => {
                answer.content.push_str(&delta);
                (base.emit)(EventKind::MessageDelta { text: delta });
            }
            ModelEvent::ToolCall { id, name, args, .. } => answer.tool_calls.push(ToolCall {
                id,
                name,
                args,
                extra_content: None,
            }),
            ModelEvent::Usage { usage, .. } => {
                receipt = Some(usage);
                (base.emit)(EventKind::Usage {
                    usage,
                    purpose: None,
                    provider: None,
                    model: None,
                    duration_ms: None,
                });
            }
            _ => {}
        }
    }
    if let (Some(probe), Some(usage), false) = (
        &agent.options.progress_probe,
        receipt,
        answer.tool_calls.is_empty(),
    ) {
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
    Ok(answer)
}

async fn run_call(agent: &AgentRun, call: &ToolCall) -> Result<ToolResult> {
    let base = &agent.options.base;
    (base.emit)(EventKind::ToolStarted { call: call.clone() });
    if let Some(persist) = &agent.options.persist_tool_start {
        persist().await?;
    }
    let mut context = base.tool_context.clone();
    context.call_id = Some(call.id.as_str().into());
    let scope = agent.options.calls.as_ref();
    let scope = scope.map(|calls| calls.open(&call.id, &base.signal));
    if let Some(scope) = &scope {
        context.signal = scope.signal().clone();
    }
    let mut result = match base.tools.prepare(call) {
        Ok(prepared) => base.tools.run(prepared, context).await,
        Err(refused) => *refused,
    };
    if scope.is_some_and(|scope| scope.cancelled()) {
        result.data = Some(serde_json::json!({ "cancelled": true }));
    }
    (base.emit)(EventKind::ToolFinished {
        call: call.clone(),
        result: Box::new(result.clone()),
    });
    Ok(result)
}

/// Takes the messages for the running turn. Tells whether there were any.
async fn take(agent: &AgentRun) -> Result<bool> {
    let Some(take) = &agent.options.take_steering else {
        return Ok(false);
    };
    let messages = take().await?;
    let any = !messages.is_empty();
    for message in messages {
        let SteeringMessage {
            text,
            notice,
            queue_id,
            display,
            actor,
            attachments,
            ..
        } = message;
        agent
            .options
            .history
            .push(Message::User(Box::new(UserMessage {
                content: text.clone(),
                images: Some(attachments).filter(|images| !images.is_empty()),
                ..UserMessage::default()
            })));
        (agent.options.base.emit)(if notice {
            EventKind::NoticeApplied(Box::new(NoticeApplied {
                text,
                ..NoticeApplied::default()
            }))
        } else {
            EventKind::SteerApplied(Box::new(SteerApplied {
                text: display.unwrap_or(text),
                queue_id,
                actor,
                ..SteerApplied::default()
            }))
        });
    }
    Ok(any)
}
