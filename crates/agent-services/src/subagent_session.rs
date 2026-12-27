//! The tools, the prompt and the options of the session a subagent runs in.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use fl_app_config::config_secrets;
use fl_base::Result;
use fl_base::json::stringify_pretty;
use fl_base::paths::{project_paths, session_paths};
use fl_config::{HarnessConfig, input_modalities, max_output_tokens};
use fl_events::event::RunRole;
use fl_policy::{RuleEngine, RuleEngineOptions};
use fl_ports::{
    ModelProvider, ResponseFormat, SessionOptions, Tool, ToolRegistry, read_only_memory,
};
use fl_prompt::{BuildPromptOptions, PromptSection, build_prompt};
use fl_proto::vision::accepts_images;
use fl_tools_session::{
    Registry, RegistryOptions, agent_chat_tool, github_for_subagent, memory_read_tool,
};

use crate::config::{context_limits, loop_limits, tool_limits, usage_price};
use crate::model_options::price_source;
use crate::subagent_child::ChildRuntime;
use crate::subagent_sandbox::ChildFolder;
use crate::vision::Vision;

/// The tools of the parent a child may have, with its own `read`, `memory` and `github`.
fn child_tools(
    runtime: &ChildRuntime,
    config: &HarnessConfig,
    child_config: &HarnessConfig,
    request: &fl_ports::SubagentChildRequest,
) -> (Arc<dyn ToolRegistry>, HashSet<String>) {
    let tools = (runtime.tools)();
    let allowed: HashSet<String> = request
        .allowed_tools
        .iter()
        .map(|name| tools.canonical_name(name))
        .collect();
    let chat = request.chat.clone().map(agent_chat_tool);
    let own = tools.list().into_iter().filter_map(|tool| {
        let spec = tool.spec();
        let apart = ["atlas", "chats", "task", "agent_chat"].contains(&spec.name.as_str());
        if !allowed.contains(&spec.name) || spec.app || apart {
            return None;
        }
        match spec.name.as_str() {
            "memory" => runtime.memory.as_ref().map(|_| memory_read_tool()),
            "read" => {
                let modalities = input_modalities(child_config);
                Some((runtime.read_tool)(!accepts_images(modalities.as_deref())))
            }
            _ => Some(github_for_subagent(&tool).unwrap_or(tool)),
        }
    });
    let list: Vec<Arc<dyn Tool>> = chat.into_iter().chain(own).collect();
    let mut options = RegistryOptions::new(tool_limits(config));
    let authorize = request.parent_authorize.clone();
    options.authorize = authorize.map(|authorize| {
        Arc::new(move |tool: &Arc<dyn Tool>, _: &fl_ports::ToolContext| {
            let name = tool.spec().name.as_str();
            authorize(if name == "agent_chat" { "task" } else { name })
        }) as _
    });
    (Registry::new(list, options), allowed)
}

fn sections(
    request: &fl_ports::SubagentChildRequest,
    sandbox: Option<String>,
) -> Vec<PromptSection> {
    let section = |id: &str, text: String, required: bool| PromptSection {
        id: Some(id.to_owned()),
        text,
        required,
        ..PromptSection::default()
    };
    let mut sections = vec![section("role", request.system_prompt.clone(), true)];
    if let Some(chat) = &request.chat {
        let me = chat.participant();
        let text = format!(
            "{}\n\nName: {}\nID: {}\nPeer messaging: {}",
            fl_base::prompt!("subagents/chat.md", trim),
            me.name,
            me.id,
            chat.inbox().peers_allowed()
        );
        sections.push(section("team-chat", text, true));
    }
    let schema = stringify_pretty(&request.spec.result_schema);
    let schema = format!("# Required result schema\n\n```json\n{schema}\n```");
    sections.push(section("result-schema", schema, true));
    if let Some(context) = request
        .parent_context
        .as_ref()
        .filter(|text| !text.is_empty())
    {
        sections.push(section(
            "parent-context",
            format!("# Parent context\n\n{context}"),
            false,
        ));
    }
    if let Some(text) = sandbox {
        sections.push(section("sandbox", text, true));
    }
    sections
}

/// Everything the child session works with.
pub(crate) async fn child_options(
    runtime: &ChildRuntime,
    config: &Arc<HarnessConfig>,
    child_config: &Arc<HarnessConfig>,
    request: &fl_ports::SubagentChildRequest,
    provider: Arc<dyn ModelProvider>,
    folder: Option<ChildFolder>,
    sandbox_section: Option<String>,
) -> Result<SessionOptions> {
    let (tools, allowed) = child_tools(runtime, config, child_config, request);
    let cwd = folder
        .as_ref()
        .map_or_else(|| runtime.cwd.clone(), |folder| folder.cwd.clone());
    let built = build_prompt(
        &cwd,
        BuildPromptOptions {
            project_root: match request.ignores_project_rules {
                true => Some(None),
                false => runtime.project_root.clone(),
            },
            tools: Some(tools.specs()),
            read_only_memory: true,
            max_prompt_tokens: Some(config.context.prompt_budget),
            response_format: Some(fl_prompt::ResponseFormat::Structured),
            sections: sections(request, sandbox_section),
            ..BuildPromptOptions::default()
        },
    )
    .await?;
    let language_config = match &config.translation {
        Some(translation) if translation.enabled => {
            let mut english = (**config).clone();
            english
                .translation
                .iter_mut()
                .for_each(|t| t.language = "en".to_owned());
            Arc::new(english)
        }
        _ => config.clone(),
    };
    let boundary = match &folder {
        Some(folder) => folder.boundary.clone(),
        None => (runtime.boundary)(),
    };
    let security: fl_ports::BoundarySource = match &folder {
        Some(folder) => {
            let fixed = folder.boundary.clone();
            Arc::new(move || fixed.clone())
        }
        None => runtime.boundary.clone(),
    };
    let checkpoints = folder
        .as_ref()
        .and_then(|folder| folder.checkpoints.clone());
    let shell_checkpoints = match &folder {
        Some(folder) => folder.shell_checkpoints.clone(),
        None => (runtime.shell_checkpoints)(),
    };
    let budget = request.budget;
    let reserved = budget.max_tokens.unwrap_or(u64::MAX);
    let rules = RuleEngineOptions {
        rules: request.permissions.clone(),
        ..RuleEngineOptions::default()
    };
    let secrets = runtime.config.clone();
    let project = runtime.cwd.clone();
    let task_budget = request.task_budget.clone();
    let clock = request.clock.clone();
    let memory = runtime
        .memory
        .clone()
        .filter(|_| allowed.contains("memory"))
        .map(read_only_memory);
    Ok(SessionOptions {
        cwd,
        provider_id: child_config.provider.clone(),
        model: child_config.model.clone(),
        provider,
        tools,
        system: built.system.into(),
        limits: tool_limits(config),
        max_output_tokens: max_output_tokens(child_config).min(reserved).max(1),
        context: context_limits(child_config),
        run_loop: fl_ports::LoopLimits {
            max_turns: u32::try_from(budget.max_turns.unwrap_or(0)).unwrap_or(u32::MAX),
            step_reflection: false,
            reasoning_sandwich: false,
            ..loop_limits(config)
        },
        log_dir: Arc::new(move |session| {
            session_paths(&project, session).map_or_else(
                |_| project_paths(&project).flecten.join("logs"),
                |paths| paths.logs,
            )
        }),
        role: Some(RunRole::Worker),
        system_parts: Some(Arc::new(built.system_parts)),
        prompt_stamp: None,
        response_format: Some(ResponseFormat::Structured),
        reasoning: child_config.reasoning,
        reasoning_levels: None,
        variant: child_config.variant.clone(),
        audio_types: fl_config::audio_types(child_config),
        modalities: input_modalities(child_config).map(Arc::new),
        preflight: false,
        shadow_verify: false,
        critic: false,
        turn_meter: false,
        clock: clock.map(|clock| Arc::new(move || Some(clock.clone())) as fl_ports::ClockSource),
        goal: None,
        budgets: fl_ports::BudgetLimits {
            max_tokens: budget.max_tokens,
            max_cost_usd: budget.max_cost,
            max_wall_clock_ms: budget.max_wall_clock_ms,
        },
        price: Some(usage_price(child_config)),
        price_for: Some(price_source(child_config)),
        external_budget_exhausted: task_budget
            .clone()
            .map(|budget| Arc::new(move || budget.stop_reason()) as fl_ports::RuntimeText),
        task_budget,
        modules: runtime.modules.clone(),
        skills: None,
        hooks: if (runtime.trusted)() {
            (runtime.hooks)(config)
        } else {
            Default::default()
        },
        memory,
        dictionary: runtime.dictionary.clone(),
        language: runtime.translation.options(&language_config)?,
        vision: Some(Arc::new(Vision::new(
            child_config.clone(),
            runtime.make_provider.clone(),
        ))),
        web_search: config.web_search.clone().map(Arc::new),
        progress_probe: None,
        on_worker_stuck: None,
        watch_terminal: None,
        take_notices: None,
        take_summary_context: None,
        take_app_contexts: None,
        connector_trouble: None,
        completion_guard: None,
        reviewed_outside: None,
        permissions: Some(Arc::new(RuleEngine::new(
            rules,
            request.parent_permissions.clone(),
            None,
        ))),
        approval_timeout: Some(std::time::Duration::ZERO),
        inherited_approvals: request.parent_approvals.clone(),
        approval_session_id: request.approval_session_id.clone(),
        permission_actor: Some(request.spec.id.clone()),
        permission_intent: request.permission_intent.clone(),
        boundary,
        security: Some(security),
        // What another agent has read is not in the context of this one.
        reads: None,
        diagnostics: None,
        checkpoints: Some(checkpoints.unwrap_or_else(|| runtime.checkpoints.clone())),
        shell_checkpoints,
        env: folder.map_or_else(|| Arc::new(BTreeMap::new()), |folder| folder.env),
        terminal: Some(fl_exec::terminal_settings(config)?),
        on_terminal_lifecycle: None,
        subagent_runner: None,
        child_inbox: request.chat.as_ref().map(|chat| chat.inbox()),
        session_id: request.session_id.clone(),
        initial_phase: None,
        interrupted: false,
        queue: None,
        save_queue: None,
        read_journal: None,
        load_history: None,
        pages: None,
        expand_prompt: None,
        save_media: Some(runtime.save_media.clone()),
        load_media: Some(runtime.load_media.clone()),
        on_event: None,
        secrets: Some(Arc::new(move || config_secrets(&secrets()))),
    })
}
