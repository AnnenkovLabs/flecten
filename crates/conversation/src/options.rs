//! What the Talker and the Worker of a chat get: their models, prompts and tools. The words for the
//! user stay with the Talker, the work with the Worker. Both see the skills and can load them.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use fl_agent_services::{
    MakeProvider, MakeReadTool, PromptStability, SystemPrompt, SystemPromptInput, context_limits,
    session_model_options, session_model_tools, subagent_model_factory, system_prompt,
};
use fl_app_config::SandboxSession;
use fl_base::Result;
use fl_config::{
    HarnessConfig, ReasoningMode, model_of, reasoning_levels, reasoning_mode, with_model_choice,
};
use fl_events::event::RunRole;
use fl_ports::{
    CodeSymbols, ExecutionBoundary, ReadTracker, ResponseFormat, SessionOptions, ShellCheckpoints,
    Tool, ToolRegistry,
};
use fl_prompt::PromptSection;
use fl_proto::model_choice::ModelChoice;
use fl_proto::reasoning_effort::ReasoningEffort;
use fl_tools_session::{Registry, RegistryOptions, context_tool};

use crate::conversation::RoleOptions;
use crate::mailbox::lock;
use crate::worker::tool::{ExecuteWorker, ask_talker_tool, criterion_tool, worker_tool};

const TALKER_TOOLS: [&str; 15] = [
    "ask",
    "atlas",
    "github",
    "chats",
    "read",
    "media_read",
    "grep",
    "glob",
    "lsp",
    "web_search",
    "web_fetch",
    "generate_image",
    "memory",
    "skill",
    "module",
];

/// What the options of both roles are made from.
pub(crate) struct RoleInput {
    /// Those of the chat.
    pub options: SessionOptions,
    pub config: Arc<HarnessConfig>,
    /// The worktree that the chat is bound to.
    pub scope: Option<Arc<SandboxSession>>,
    pub sections: Vec<PromptSection>,
    pub execute: ExecuteWorker,
    /// `None` when the instructions of the project may not be read.
    pub project_root: Option<PathBuf>,
    /// The model picked for this chat.
    pub choice: Option<ModelChoice>,
    pub stability: Arc<Mutex<PromptStability>>,
    /// `None` maps the repository for the Worker.
    pub repo_map: Option<bool>,
    pub symbols: Option<Arc<dyn CodeSymbols>>,
    /// Files the roles read, kept through changes of the options.
    pub talker_reads: Arc<dyn ReadTracker>,
    pub worker_reads: Arc<dyn ReadTracker>,
    pub make_provider: MakeProvider,
    pub read_tool: MakeReadTool,
    /// `module` without the right to run anything.
    pub module_inspection: Option<Arc<dyn Tool>>,
}

/// Lets a session read, write and run commands in a worktree.
pub(crate) fn bind_to_sandbox(options: &mut SessionOptions, scope: &SandboxSession) {
    options.cwd.clone_from(&scope.cwd);
    options.checkpoints = Some(Arc::new(scope.checkpoints.clone()));
    let shell = scope.shell_checkpoints.clone();
    options.shell_checkpoints = shell.map(|shell| shell as Arc<dyn ShellCheckpoints>);
    options.boundary = ExecutionBoundary {
        sandbox: scope.sandbox.clone(),
        os_sandbox: scope.os_sandbox.clone(),
    };
    options.security = Some(scope.security());
    options.env = Arc::new(scope.env.clone());
}

/// Makes the options of both roles.
pub(crate) async fn role_options(input: RoleInput) -> Result<RoleOptions> {
    let mut base = input.options.clone();
    if let Some(scope) = &input.scope {
        bind_to_sandbox(&mut base, scope);
    }
    let own = &input.config.conversation;
    let chosen = input.choice.as_ref().or(own.worker.as_ref());
    let with = |config: &Arc<HarnessConfig>, choice: Option<&ModelChoice>| match choice {
        Some(choice) => Arc::new(with_model_choice(config, choice)),
        None => config.clone(),
    };
    let worker_config = with(&input.config, chosen);
    let talker_config = with(&worker_config, own.talker.as_ref());
    let tools = |config| session_model_tools(config, base.tools.clone(), &input.read_tool);
    let worker_source = tools(&worker_config);
    let talker_source = tools(&talker_config);
    let talker_tools = talker_registry(&input, &talker_source, &worker_source)?;
    let worker_tools = worker_registry(&input, &worker_source)?;

    let prompt = |config: &Arc<HarnessConfig>, tools: &Arc<dyn ToolRegistry>, role, repo_map| {
        system_prompt(SystemPromptInput {
            sections: input.sections.clone(),
            role: Some(role),
            project_root: Some(input.project_root.clone()),
            symbols: input.symbols.clone(),
            // The refresh before a run has just taken the state of git.
            reuse_git: true,
            repo_map,
            ..SystemPromptInput::new(base.cwd.clone(), config.clone(), tools.clone())
        })
    };
    let (talker_prompt, worker_prompt) = tokio::try_join!(
        prompt(&talker_config, &talker_tools, RunRole::Talker, None),
        prompt(
            &worker_config,
            &worker_tools,
            RunRole::Worker,
            input.repo_map
        ),
    )?;
    let stable = |role, prompt, tools: &Arc<dyn ToolRegistry>| -> Arc<SystemPrompt> {
        let folder = base.cwd.to_string_lossy();
        let id = base.session_id.as_deref();
        let mut stability = lock(&input.stability);
        stability.stabilize_role(id, role, Arc::new(prompt), &**tools, false, &folder)
    };

    let shape = |config: &Arc<HarnessConfig>, configured: bool| {
        let mut options = base.clone();
        if configured {
            let same = config.provider == base.provider_id
                && config.model == base.model
                && config.variant == base.variant;
            let provider = same.then(|| base.provider.clone());
            session_model_options(config, &input.make_provider, provider).apply(&mut options);
        }
        options.context = context_limits(config);
        let factory = options.subagent_runner.take();
        options.subagent_runner = factory.map(|own| subagent_model_factory(own, config));
        options.language = None;
        options
    };
    let mut talker = shape(&talker_config, own.talker.is_some() || chosen.is_some());
    let reasoning = own.talker.as_ref().and_then(|choice| choice.reasoning);
    talker.reasoning = Some(reasoning.unwrap_or(ReasoningEffort::None));
    talker.variant.clone_from(&talker_config.variant);
    talker.reads = Some(input.talker_reads.clone());
    talker.role = Some(RunRole::Talker);
    talker.response_format = Some(ResponseFormat::Conversation);
    stable(RunRole::Talker, talker_prompt, &talker_tools).apply(&mut talker);
    talker.tools = talker_tools;

    let mut worker = shape(&worker_config, chosen.is_some());
    let model = model_of(
        &worker_config,
        &worker_config.provider,
        &worker_config.model,
    );
    let levels = match reasoning_mode(model) {
        ReasoningMode::Effort => reasoning_levels(model),
        _ => Vec::new(),
    };
    worker.reasoning_levels = Some(Arc::new(levels));
    worker.reads = Some(input.worker_reads.clone());
    worker.role = Some(RunRole::Worker);
    stable(RunRole::Worker, worker_prompt, &worker_tools).apply(&mut worker);
    worker.tools = worker_tools;
    Ok(RoleOptions { talker, worker })
}

/// A registry over some tools of `source`, which decides about their use. `own` tools of the chat
/// are always allowed.
fn registry(
    tools: Vec<Arc<dyn Tool>>,
    own: Vec<Arc<dyn Tool>>,
    source: &Arc<dyn ToolRegistry>,
    rights: &Arc<dyn ToolRegistry>,
    options: &SessionOptions,
) -> Arc<dyn ToolRegistry> {
    let names: Vec<String> = own.iter().map(|tool| tool.spec().name.clone()).collect();
    let rights = rights.clone();
    let mut settings = RegistryOptions::new(options.limits);
    if let Some(level) = source.waits_up_to() {
        settings.deferred = true;
        settings.waits_up_to = level;
    }
    settings.authorize = Some(Arc::new(move |tool, context| {
        let name = &tool.spec().name;
        if names.contains(name) {
            return None;
        }
        rights.authorize(name, context)
    }));
    Registry::new(tools.into_iter().chain(own).collect(), settings)
}

fn talker_registry(
    input: &RoleInput,
    source: &Arc<dyn ToolRegistry>,
    worker: &Arc<dyn ToolRegistry>,
) -> Result<Arc<dyn ToolRegistry>> {
    let remembers = input.options.memory.is_some();
    let tools = source.list().into_iter().filter_map(|tool| {
        let spec = tool.spec();
        let name = spec.name.as_str();
        let is_his = TALKER_TOOLS.contains(&name) || spec.roles.contains(&RunRole::Talker);
        if !is_his || (name == "memory" && !remembers) {
            return None;
        }
        match name {
            // Its notes name the model that does the work, so the Talker takes the Worker's.
            "chats" => Some(worker.get("chats").unwrap_or(tool)),
            "module" => input.module_inspection.clone(),
            _ => Some(tool),
        }
    });
    let own = vec![worker_tool(&input.execute)?];
    Ok(registry(
        tools.collect(),
        own,
        source,
        worker,
        &input.options,
    ))
}

fn worker_registry(
    input: &RoleInput,
    source: &Arc<dyn ToolRegistry>,
) -> Result<Arc<dyn ToolRegistry>> {
    let remembers = input.options.memory.is_some();
    let mut tools = source.list();
    tools.retain(|tool| {
        let spec = tool.spec();
        // Tools of the conversation itself stay with the Talker.
        !matches!(spec.name.as_str(), "done" | "context" | "chats")
            && spec.roles.contains(&RunRole::Worker)
            && (remembers || spec.name != "memory")
    });
    let mut own = Vec::new();
    if input.options.pages.is_some() {
        own.push(context_tool());
    }
    own.push(criterion_tool(&input.execute)?);
    own.push(ask_talker_tool(&input.execute)?);
    Ok(registry(tools, own, source, source, &input.options))
}
