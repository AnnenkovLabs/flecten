//! The run as a service: a module may put its own driver around the loop or in its place. The
//! queue, budgets, approvals, the journal and the interface stay those of the session.

use fl_base::error::codes;
use fl_base::{Abort, BoxFuture, Error, Result, abortable};
use fl_events::provider::ToolSchema;
use fl_ports::{
    AgentServiceInput, HarnessService, LoopResult, ServiceCall, ServiceLive, ServiceNext,
    ServiceReply, Services,
};
use serde::Deserialize;

use crate::engine::run_loop;
use crate::parts::LoopRun;

/// Runs the agent until the work is done, the user stops it or a limit is reached. The history of
/// the options has the whole conversation afterwards.
pub fn run_agent(mut run: LoopRun) -> BoxFuture<'static, Result<LoopResult>> {
    Box::pin(async move {
        let base = &mut run.options.base;
        base.tools = base
            .tools
            .clone()
            .for_session(&run.options.history.messages());
        match base.tool_context.services.clone() {
            Some(services) if services.has(HarnessService::Agent.as_str()) => {
                through_modules(&*services, run).await
            }
            _ => run_loop(run).await,
        }
    })
}

async fn through_modules(services: &dyn Services, run: LoopRun) -> Result<LoopResult> {
    let options = &run.options;
    let base = &options.base;
    let (signal, history) = (base.signal.clone(), options.history.clone());
    signal.check()?;
    let tools = base.tools.specs();
    let input = AgentServiceInput {
        prompt: run.prompt.clone(),
        session_id: base.tool_context.session_id.to_string(),
        role: base.role,
        system: base.system.to_string(),
        tools: tools.clone(),
        messages: history.messages().to_vec(),
        max_turns: options.max_turns,
        attachments: Some(options.attachments.clone()).filter(|images| !images.is_empty()),
        max_tokens: Some(base.max_tokens),
        context_window: Some(base.limits.window),
        reasoning: base.reasoning,
        variant: base.variant.clone(),
    };
    let live = ServiceLive {
        context: Some(base.tool_context.clone()),
        provider: Some(base.provider.clone()),
        emit: Some(base.emit.clone()),
        stop: base.stop_signal.clone(),
        services: None,
    };
    let input = serde_json::to_value(&input)?;
    let call = ServiceCall::new(HarnessService::Agent, input, signal.clone(), live);
    let reply = abortable(services.invoke(call, Some(own_step(run, tools))), &signal).await?;
    signal.check()?;
    let result = LoopResult::deserialize(reply.into_value()?)
        .map_err(|error| Error::invalid(format!("harness.agent answered wrongly: {error}")))?;
    if result.messages != *history.messages() {
        history.replace(result.messages.clone());
    }
    Ok(result)
}

/// The built-in loop below the modules; it works with what the last of them passes on.
fn own_step(run: LoopRun, tools: Vec<ToolSchema>) -> ServiceNext {
    let system = run.options.base.system.clone();
    std::sync::Arc::new(move |call| {
        let (run, system, tools) = (run.clone(), system.clone(), tools.clone());
        Box::pin(async move {
            let input = AgentServiceInput::deserialize(&call.input)
                .map_err(|error| Error::invalid(format!("Invalid agent run: {error}")))?;
            if input.system != *system || input.tools != tools {
                return Err(Error::new(
                    codes::INVALID_INPUT,
                    "Agent services must preserve the system prompt and provider tool definitions",
                ));
            }
            let result = run_loop(changed(run, input, call)).await?;
            Ok(ServiceReply::Value(serde_json::to_value(result)?))
        })
    })
}

/// The run with what the modules changed.
fn changed(mut run: LoopRun, input: AgentServiceInput, call: ServiceCall) -> LoopRun {
    let options = &mut run.options;
    if input.messages != *options.history.messages() {
        options.history.replace(input.messages);
    }
    run.prompt = input.prompt;
    options.max_turns = input.max_turns;
    options.attachments = input.attachments.unwrap_or_default();
    let base = &mut options.base;
    base.max_tokens = input.max_tokens.unwrap_or(base.max_tokens);
    base.limits.window = input.context_window.unwrap_or(base.limits.window);
    base.reasoning = input.reasoning;
    base.variant = input.variant;
    base.signal = Abort::any(&[base.signal.clone(), call.signal]);
    let live = call.live;
    if let Some(context) = live.context {
        base.tool_context = context;
    }
    base.tool_context.signal = base.signal.clone();
    if live.services.is_some() {
        base.tool_context.services = live.services;
    }
    if let Some(provider) = live.provider {
        base.provider = provider;
    }
    if let Some(emit) = live.emit {
        base.emit = emit;
    }
    base.stop_signal = live.stop.or(base.stop_signal.take());
    run
}
