//! What the agent loop of a run gets.

use std::sync::Arc;

use fl_agent_context::{CompactionOptions, LoopOptions, RunGuardOptions};
use fl_base::{Result, env};
use fl_context::dictionary::session_dictionary;
use fl_delegation::subagents::{ParentRun, inherit_by_children};
use fl_events::event::RunRole;
use fl_ports::{
    EventSink, PaceMode, ResponseFormat, RunBudget, SessionLanguage, SessionOptions, ToolContext,
};

use crate::Emit;
use crate::active_run::ActiveRun;
use crate::available_tools::session_tools;
use crate::before_run::{pre_prompt_hooks, preflight};
use crate::hooks::SessionHooks;
use crate::media::{load_tool_media, save_tool_media};
use crate::memory::session_memory;
use crate::parts::AgentRun;
use crate::run_input::prompt_with_hook_context;
use crate::run_start::Run;
use crate::runtime::{Runtime, with};
use crate::side_models::{InputToTranslate, run_vision, translated_input};
use crate::steering::take_session_steering;
use crate::tool_options::{SharedTools, omitted_todos, session_tool_context};

/// What a run talks to beside its model.
pub(crate) struct RunLinks {
    pub emit: Emit,
    pub hooks: SessionHooks,
    pub language: Option<Arc<dyn SessionLanguage>>,
}

/// Does everything that comes before the first request, and puts together the loop.
pub(crate) async fn loop_options(
    runtime: &Arc<Runtime>,
    run: &Run,
    links: &RunLinks,
) -> Result<AgentRun> {
    let (options, active) = (&run.options, &run.active);
    let (session_id, controller) = (active.session_id.as_str(), &active.controller);
    let (extras, wake) = (&run.request.extras, run.is_summary_wake());
    controller.check()?;
    if let Some(modules) = &options.modules {
        let messages = run.history.messages();
        modules
            .prepare(session_id, &messages, controller.clone())
            .await?;
    }
    runtime.flush().await?;
    let contexts = pre_prompt_hooks(run, &links.hooks).await?;
    let first = translated_input(
        links.language.as_deref(),
        InputToTranslate {
            prompt: &run.request.prompt,
            input: &prompt_with_hook_context(&run.prepared.input, &contexts),
            time: &run.time,
            history: &run.history,
            options,
            session_id,
            resumed: extras.resumed || extras.continuation,
        },
        &links.emit,
    )
    .await?;
    let reads = runtime.reads.of(session_id, options);
    let pace = run.clock.mode();
    let preflight = preflight(runtime, run, reads.clone(), pace).await;
    let memory = env::text("FLECTEN_NO_MEMORY")
        .is_none_or(|value| value != "1")
        .then(|| session_memory(options, session_id, &first.system, &run.history))
        .flatten();
    let dictionary = session_dictionary(options, &run.request.prompt, session_id);
    let tools = session_tools(options, &*runtime.diagnostics, memory.is_some(), wake);
    let tools = runtime
        .stable_tools
        .keep(tools, session_id, &run.history, &options.model);
    let emit = accounting(runtime, options, active, &links.emit);
    let writer = runtime
        .compaction
        .writer(session_id, options, memory.clone(), emit.clone())
        .await?;
    let shared = SharedTools {
        reads,
        approvals: &runtime.approvals,
        questions: &runtime.questions,
    };
    let parent = ParentRun {
        provider: options.provider_id.clone(),
        model: options.model.clone(),
        variant: options.variant.clone(),
        reasoning: run.request.reasoning,
        difficulty: run.prepared.difficulty,
        clock: run.clock.clone(),
    };
    let runner = options.subagent_runner.clone();
    let tool_context = ToolContext {
        inspect_image: run_vision(options, active, &links.emit),
        save_media: Some(save_tool_media(options.clone(), session_id)),
        subagents: Some(Arc::new(runtime.subagents.clone())),
        subagent_runner: runner.map(|runner| inherit_by_children(runner, parent)),
        wait_signal: Some(active.stop.clone()),
        memory: memory.clone().map(|memory| Arc::new(memory) as _),
        omitted_todos: Some(omitted_todos(run.goal.clone())),
        permission_intent: run.authority.read.clone(),
        diagnostics: Some(runtime.diagnostics.clone()),
        terminals: Some(runtime.terminals.clone()),
        ..session_tool_context(options, session_id, controller.clone(), shared)
    };
    let take = Arc::downgrade(runtime);
    let base = CompactionOptions {
        role: options.role,
        system_parts: first.system_parts.unwrap_or_default(),
        reasoning: run.reasoning(),
        variant: options.variant.clone(),
        breaker: runtime.compaction.breaker.clone(),
        page_writer: Some(writer),
        take_request: Some(Arc::new(move || take.upgrade()?.compaction.take())),
        stop_signal: Some(active.stop.clone()),
        hooks: links.hooks.runner.clone(),
        language: links.language.clone().map(SessionLanguage::for_run),
        approved_plan: Some(Arc::new(fl_policy::approved_plan)),
        ..CompactionOptions::new(
            options.provider.clone(),
            tools,
            &first.system,
            options.context,
            options.max_output_tokens,
            emit,
            tool_context,
        )
    };
    let limits = (
        options.external_budget_exhausted.clone(),
        active.budget.clone(),
    );
    let (journal, steered) = (runtime.clone(), runtime.clone());
    let owner = session_id.to_owned();
    let agent = LoopOptions {
        user_source: run.authority.user_source.clone(),
        allow_user_memory: run.authority.allow_user_memory,
        synthetic_prompt: extras.continuation || extras.internal,
        sent_at: Some(run.time.sent_at),
        difficulty: run.prepared.difficulty,
        recordings: run.prepared.attached.snapshot.recordings.clone(),
        attachments: run.prepared.attached.parts.clone(),
        original_prompt: Some(run.request.prompt.clone()),
        preflight_text: preflight.text,
        shadow_check_command: preflight.check,
        response_format: if wake {
            Some(ResponseFormat::Conversation)
        } else {
            options.response_format
        },
        memory,
        dictionary: dictionary.map(|dictionary| Arc::new(tokio::sync::Mutex::new(dictionary))),
        modules: options.modules.clone().filter(|_| !wake),
        skills: options.skills.clone().filter(|_| !wake),
        load_media: Some(load_tool_media(options.clone(), session_id)),
        max_turns: if wake { 1 } else { options.run_loop.max_turns },
        continuations: options.run_loop.continuations,
        parallel_tools: options.run_loop.parallel_tools,
        completion_guard: options.completion_guard.clone(),
        take_steering: (!wake)
            .then(|| Arc::new(move || take_session_steering(&steered, &owner)) as _),
        calls: Some(runtime.calls.clone()),
        persist_tool_start: Some(Arc::new(move || journal.flush())),
        budget_exhausted: Some(Arc::new(move || {
            let outside = limits.0.as_ref().and_then(|exhausted| exhausted());
            outside.or_else(|| limits.1.stop_reason())
        })),
        clock: Some(run.clock.clone()),
        ..LoopOptions::new(base, run.history.clone())
    };
    Ok(AgentRun {
        prompt: first.input,
        options: with_guards(agent, options, wake, pace),
        goal: run.goal.clone(),
        retry: runtime.retry.clone(),
    })
}

/// Tells the events of the loop and keeps the books. It holds the session weakly, as the page
/// writer of the session keeps it.
fn accounting(
    runtime: &Arc<Runtime>,
    options: &Arc<SessionOptions>,
    active: &Arc<ActiveRun>,
    emit: &Emit,
) -> EventSink {
    let (options, active, emit) = (options.clone(), active.clone(), emit.clone());
    with(&runtime.me, move |runtime, event| {
        runtime.compaction.note(&active.session_id, &event);
        active.account(event, &options, &emit);
    })
}

/// Guards and checks of the work. A click in a summary, structured roles and the talker have none.
fn with_guards(
    agent: LoopOptions,
    options: &SessionOptions,
    summary_wake: bool,
    pace: PaceMode,
) -> LoopOptions {
    if summary_wake
        || options.response_format == Some(ResponseFormat::Structured)
        || options.role == Some(RunRole::Talker)
    {
        return agent;
    }
    let shared_limits = options
        .task_budget
        .as_ref()
        .is_some_and(|budget| budget.has_limits());
    let own_limits = options.budgets.max_tokens.is_some() || options.budgets.max_cost_usd.is_some();
    let reviewed = options.reviewed_outside.clone();
    LoopOptions {
        progress_probe: options
            .progress_probe
            .clone()
            .filter(|_| !shared_limits && !own_limits),
        critic: options.critic && pace != PaceMode::Sprint,
        turn_meter: options.turn_meter,
        fresh_look: Some(Arc::new(move || {
            let reviewed = reviewed.clone();
            Box::pin(async move {
                Ok(match reviewed {
                    Some(reviewed) => !reviewed().await,
                    None => true,
                })
            })
        })),
        guards: RunGuardOptions {
            // The same effort through a session keeps the cache of the provider.
            reasoning_sandwich: false,
            step_reflection: options.run_loop.step_reflection,
            on_stuck: options.on_worker_stuck.clone(),
        },
        ..agent
    }
}
