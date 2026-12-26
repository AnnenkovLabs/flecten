//! A loop with only what a session can see: requests, calls, messages for the running turn, stops
//! and limits.

use fl_base::Result;
use fl_events::event::{MessageFinished, NoticeApplied, SteerApplied};
use fl_events::message::{AssistantMessage, ToolMessage, UserMessage};
use fl_events::provider::{ModelEvent, ModelRequest};
use fl_events::tool::ToolCall;
use fl_events::{EventKind, Message, ToolResult};
use fl_ports::{LoopResult, LoopStop, SteeringMessage};
use fl_session::AgentRun;
use futures_util::StreamExt;

pub async fn agent_loop(agent: AgentRun) -> Result<LoopResult> {
    let AgentRun {
        prompt, options, ..
    } = &agent;
    let (base, history) = (&options.base, &options.history);
    if options.resume.is_none() {
        history.push(Message::User(Box::new(UserMessage {
            content: prompt.clone(),
            memory_source: options.user_source.clone(),
            difficulty: options.difficulty,
            ..UserMessage::default()
        })));
    }
    let mut turns = 0;
    let end = |stop_reason, summary: String, turns| {
        Ok(LoopResult {
            stop_reason,
            last_text: summary.clone(),
            summary,
            turns,
            usage: Default::default(),
            done: None,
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
            return end(LoopStop::MaxTurns, String::new(), turns);
        }
        take(&agent).await?;
        turns += 1;
        (base.emit)(EventKind::TurnStarted { turn: turns.into() });
        let answer = ask(&agent).await?;
        let (content, calls) = (answer.content.clone(), answer.tool_calls.clone());
        history.push(Message::Assistant(answer));
        for call in &calls {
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
        if calls.is_empty() && !stopping() && !take(&agent).await? {
            return end(LoopStop::End, content, turns);
        }
    }
}

async fn ask(agent: &AgentRun) -> Result<AssistantMessage> {
    let base = &agent.options.base;
    let request = ModelRequest {
        system: base.system.to_string(),
        messages: agent.options.history.messages(),
        tools: std::sync::Arc::new(base.tools.specs()),
        max_tokens: base.max_tokens,
        ..ModelRequest::default()
    };
    let mut stream = base.provider.stream(request, base.signal.clone(), None);
    let mut answer = AssistantMessage::default();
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
            ModelEvent::Usage { usage, .. } => (base.emit)(EventKind::Usage {
                usage,
                purpose: None,
                provider: None,
                model: None,
                duration_ms: None,
            }),
            _ => {}
        }
    }
    (base.emit)(EventKind::MessageFinished(Box::new(MessageFinished {
        text: answer.content.clone(),
        tool_calls: answer.tool_calls.clone(),
        ..MessageFinished::default()
    })));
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
    let result = match base.tools.prepare(call) {
        Ok(prepared) => base.tools.run(prepared, context).await,
        Err(refused) => *refused,
    };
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
            ..
        } = message;
        agent.options.history.push(Message::user(text.clone()));
        (agent.options.base.emit)(if notice {
            EventKind::NoticeApplied(Box::new(NoticeApplied {
                text,
                ..NoticeApplied::default()
            }))
        } else {
            EventKind::SteerApplied(Box::new(SteerApplied {
                text: display.unwrap_or(text),
                queue_id,
                ..SteerApplied::default()
            }))
        });
    }
    Ok(any)
}
