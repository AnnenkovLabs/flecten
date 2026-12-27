//! The loop, the executor, hooks, terminals and checks that every chat is made with.

use std::path::Path;
use std::sync::Arc;

use fl_agent_context::{ChatHistory, CompactionOptions, LoopOptions};
use fl_base::{BoxFuture, Result};
use fl_conversation::{ChatParts, QuestionTurn};
use fl_diagnostics::{DiagnosticsService, ServersAllowed};
use fl_events::EventKind;
use fl_events::provider::StopReason;
use fl_exec::{TerminalManager, default_terminal_settings};
use fl_loop::{AnswerProgress, AnswerRequest, LoopParts, LoopRun, OpenModelStream};
use fl_ports::{RegistryMaker, ToolContext};
use fl_session::{AgentRun, SessionParts, SurfaceCall};
use fl_session_host::LineOrigins;
use fl_tool_exec::{ToolExecution, execute_calls};
use fl_tool_util::ReadTracker;

/// Everything a chat is built from beside its options.
pub(crate) fn chat_parts(origins: Arc<LineOrigins>, trusted: ServersAllowed) -> ChatParts {
    let open: OpenModelStream = Arc::new(fl_hooks::service_model_stream);
    let nested = fl_tools_session::registry_maker();
    ChatParts {
        session: session_parts(open.clone(), nested.clone(), trusted),
        mark_delegation: Arc::new(move |event| origins.mark(event)),
        open_model_stream: Arc::new(|provider, request, signal, services| {
            fl_hooks::service_model_stream(provider, request, signal, services, None)
        }),
        ask_model: Arc::new(move |turn| Box::pin(ask(turn, open.clone(), nested.clone()))),
    }
}

fn session_parts(
    open: OpenModelStream,
    nested: RegistryMaker,
    trusted: ServersAllowed,
) -> SessionParts {
    let parts = LoopParts {
        model_stream: open,
        nested: nested.clone(),
    };
    SessionParts {
        run_agent: Arc::new(move |run: AgentRun| {
            fl_loop::run_agent(LoopRun {
                prompt: run.prompt,
                options: run.options,
                goal: Some(run.goal),
                retry: Some(run.retry),
                parts: parts.clone(),
            })
        }),
        run_surface_call: Arc::new(move |call| run_surface_call(call, &nested)),
        hooks: Arc::new(|source, report| fl_hooks::create_hook_runner(source, Some(report))),
        language: fl_loop::translation::start_language(),
        terminals: Arc::new(|settings| {
            let settings = settings.unwrap_or_else(default_terminal_settings);
            Arc::new(TerminalManager::new(settings))
        }),
        diagnostics: Arc::new(move |cwd: &Path| {
            Arc::new(DiagnosticsService::new(cwd, trusted.clone()))
        }),
        reads: Arc::new(|| Arc::new(ReadTracker::new())),
    }
}

/// A call from the page of a module. It is not a call of the model: only its hooks are told, for a
/// result without a call would break the replay of the chat.
fn run_surface_call(
    call: SurfaceCall,
    nested: &RegistryMaker,
) -> BoxFuture<'static, Result<Option<fl_events::ToolResult>>> {
    let tools = nested(vec![call.tool], call.context.limits, Arc::new(|_, _| None));
    let on_hook = call.on_hook;
    let emit = Arc::new(move |event| {
        if let EventKind::HookFinished { hook } = event {
            on_hook(*hook);
        }
    });
    let mut execution = ToolExecution::new(tools, call.context, nested.clone(), emit);
    execution.calls = Some(call.calls);
    execution.hooks = call.hooks;
    Box::pin(async move {
        let batch = execute_calls(vec![call.call], execution).await;
        match batch.failure {
            Some(failure) => Err(failure),
            None => Ok(batch.results.into_iter().next().map(|call| call.result)),
        }
    })
}

/// One answer of the Talker's model without tools.
async fn ask(
    turn: QuestionTurn,
    open: OpenModelStream,
    nested: RegistryMaker,
) -> Result<Option<String>> {
    let options = turn.options;
    let id = &turn.session_id;
    let context = ToolContext {
        services: options
            .modules
            .as_ref()
            .map(|modules| modules.services(Some(id))),
        ..ToolContext::new(
            id,
            &options.cwd,
            &(options.log_dir)(id),
            options.limits,
            Arc::new(ReadTracker::new()),
            turn.signal,
        )
    };
    let mut limits = options.context;
    limits.reserve = 0;
    let base = CompactionOptions {
        reasoning: options.reasoning,
        variant: options.variant.clone(),
        ..CompactionOptions::new(
            options.provider.clone(),
            nested(Vec::new(), options.limits, Arc::new(|_, _| None)),
            &turn.system,
            limits,
            turn.max_tokens,
            turn.emit,
            context,
        )
    };
    let options = LoopOptions::new(base, ChatHistory::new(turn.messages));
    let request = AnswerRequest {
        options: &options,
        open: &open,
        execution: None,
        repair: None,
    };
    let answer = fl_loop::stream_answer(request, &mut AnswerProgress::default()).await?;
    let finished = answer.stop == StopReason::End && answer.message.tool_calls.is_empty();
    Ok(finished.then_some(answer.message.content))
}
