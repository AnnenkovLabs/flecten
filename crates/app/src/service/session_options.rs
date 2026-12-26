//! The options of a chat with the settings, tools and prompt in force.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use fl_agent_services::{
    MakeProvider, MakeReadTool, PromptStability, SessionModels, SystemPrompt, Translation,
    approval_timeout, has_configured_hooks, loop_limits, run_budgets, session_model_options,
    session_model_tools, subagent_model_factory, tool_limits,
};
use fl_app_config::{ShellSnapshots, config_secrets, kinetic_run_flags};
use fl_base::paths::ProjectTrust;
use fl_checkpoints::CheckpointStore;
use fl_config::HarnessConfig;
use fl_events::hooks::HookDefinitions;
use fl_exec::{default_terminal_settings, terminal_settings};
use fl_hooks::configured_hooks;
use fl_mcp_host::ExtensionRuntime;
use fl_modules::ModuleService;
use fl_orchestration::LedCaps;
use fl_policy::RuleEngine;
use fl_ports::{
    ExecutionBoundary, ModelSelection, SessionOptions, SessionPool, SubagentRunnerFactory,
    TerminalSettings, ToolRegistry,
};
use fl_session_host::{SessionStorage, connect_session_files};
use fl_skills::{SkillActivations, SkillService, replay_skill_activations};
use fl_workspace::IdeTerminal;

use super::commands::SlashCommands;
use super::host::Configured;
use crate::live::Live;
use crate::ports::dictionary::ProjectDictionary;
use crate::ports::memory::ProjectMemory;

/// The parts every chat of the project shares. What changes while the app runs is read at the
/// moment the options are made.
pub(crate) struct ChatSettings {
    pub cwd: PathBuf,
    pub project_root: Option<PathBuf>,
    pub config: Live<Arc<HarnessConfig>>,
    pub trust: Live<ProjectTrust>,
    pub provider: Live<Configured>,
    pub tools: Live<Arc<dyn ToolRegistry>>,
    /// None until the definitions of subagents were read.
    pub subagents: Live<Option<SubagentRunnerFactory>>,
    pub prompt: Live<Arc<SystemPrompt>>,
    pub boundary: Live<ExecutionBoundary>,
    pub stability: Arc<Mutex<PromptStability>>,
    pub make: MakeProvider,
    pub read_tool: MakeReadTool,
    pub translation: Translation,
    pub models: SessionModels,
    pub logs: Arc<SessionStorage>,
    pub modules: Arc<ModuleService>,
    pub servers: Arc<ExtensionRuntime>,
    pub skills: Arc<SkillService>,
    pub activations: SkillActivations,
    pub permissions: Arc<RuleEngine>,
    pub caps: Arc<LedCaps>,
    pub memory: Arc<ProjectMemory>,
    pub dictionary: Arc<ProjectDictionary>,
    pub checkpoints: CheckpointStore,
    pub shell: Arc<ShellSnapshots>,
    pub terminal: Arc<IdeTerminal>,
    pub commands: Arc<SlashCommands>,
    pub pool: Arc<dyn SessionPool>,
}

/// The settings of terminals. Bad ones do not close the chat: the defaults apply.
pub(crate) fn terminal_settings_of(config: &HarnessConfig) -> TerminalSettings {
    terminal_settings(config).unwrap_or_else(|_| default_terminal_settings())
}

/// The terminals of the user: without a choice they open their own shell, not the plain one that
/// an agent gets.
pub(super) fn user_terminal_settings(config: &HarnessConfig) -> TerminalSettings {
    TerminalSettings {
        shell: config.terminal.shell.clone().unwrap_or_default(),
        ..terminal_settings_of(config)
    }
}

impl ChatSettings {
    pub fn trusted(&self) -> bool {
        self.trust.get() == ProjectTrust::Trusted
    }

    /// The hooks of the settings, none in a folder that is not trusted.
    fn hooks(&self, config: &HarnessConfig) -> HookDefinitions {
        if self.trusted() && has_configured_hooks(&config.hooks) {
            configured_hooks(&config.hooks)
        } else {
            HookDefinitions::default()
        }
    }

    fn subagent_runner(&self, config: &HarnessConfig) -> Option<SubagentRunnerFactory> {
        let factory = self.subagents.get()?;
        Some(subagent_model_factory(factory, config))
    }

    /// The prompt an open chat goes on with.
    fn frozen_prompt(&self, id: Option<&str>) -> Arc<SystemPrompt> {
        let stability = self
            .stability
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        stability.current(id, self.prompt.get())
    }

    /// Brings the options of a chat up to the settings in force now.
    pub fn apply(&self, id: Option<&str>, options: &mut SessionOptions) {
        let config = self.config.get();
        let current = self.models.apply(&config, id);
        let shared = Arc::ptr_eq(&current, &config).then(|| self.provider.get().provider);
        session_model_options(&current, &self.make, shared).apply(options);
        options.modules = Some(Arc::new(self.modules.runtime().clone()));
        options.skills = Some(self.skills.scout.clone());
        // A Talker translates for itself; a broken translation model leaves the chat untranslated.
        options.language = if self.models.conversation(id) {
            None
        } else {
            self.translation.options(&current).ok().flatten()
        };
        options.subagent_runner = self.subagent_runner(&current);
        options.tools = session_model_tools(&current, self.tools.get(), &self.read_tool);
        self.frozen_prompt(id).apply(options);
        options.limits = tool_limits(&config);
        options.run_loop = loop_limits(&config);
        let flags = kinetic_run_flags(self.project_root.as_deref());
        options.preflight = flags.preflight;
        options.shadow_verify = flags.shadow_verify;
        options.critic = flags.critic;
        options.turn_meter = flags.turn_meter;
        options.hooks = self.hooks(&config);
        options.permissions = Some(self.permissions.clone());
        options.approval_timeout = Some(approval_timeout(&config));
        options.budgets = run_budgets(&config);
        options.boundary = self.boundary.get();
        let boundary = self.boundary.clone();
        options.security = Some(Arc::new(move || boundary.get()));
        options.terminal = Some(terminal_settings_of(&config));
        let (terminal, live) = (self.terminal.clone(), self.config.clone());
        options.on_terminal_lifecycle = Some(Arc::new(move |event| {
            terminal.attach_agent(event, &config_secrets(&live.get()));
        }));
        options.shell_checkpoints = self.shell.service().map(|service| service as _);
        options.memory = Some(self.memory.clone());
        options.dictionary = Some(self.dictionary.clone());
        options.web_search = config.web_search.clone().map(Arc::new);
        let live = self.config.clone();
        options.secrets = Some(Arc::new(move || config_secrets(&live.get())));
        if let Some(id) = id {
            self.caps.apply(&current, id, options);
        }
        options.take_app_contexts = Some(self.servers.take_app_contexts());
        options.connector_trouble = Some(self.servers.connector_trouble());
    }

    /// Gives a chat the refreshed tools, prompt, hooks and subagents.
    pub fn refresh(
        &self,
        id: Option<&str>,
        options: &mut SessionOptions,
        prompt: &Arc<SystemPrompt>,
        force: bool,
    ) {
        let config = self.config.get();
        let current = self.models.apply(&config, id);
        options.tools = session_model_tools(&current, self.tools.get(), &self.read_tool);
        let prompt = {
            let mut stability = self
                .stability
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            stability.resolve(id, prompt.clone(), force)
        };
        prompt.apply(options);
        options.hooks = self.hooks(&config);
        options.subagent_runner = self.subagent_runner(&current);
    }

    /// The options of a chat, or of a new one, with its files.
    pub fn options(&self, id: Option<&str>) -> SessionOptions {
        let config = self.config.get();
        let mut options = SessionOptions::bare(
            &self.cwd,
            self.provider.get().provider,
            self.tools.get(),
            "".into(),
            tool_limits(&config),
        );
        self.apply(id, &mut options);
        options.checkpoints = Some(Arc::new(self.checkpoints.clone()));
        let activations = self.activations.clone();
        let replay = Arc::new(move |id: &str, events: &[_]| {
            activations.clear(id);
            replay_skill_activations(id, events, &activations);
        });
        connect_session_files(&self.logs, replay, &mut options);
        let commands = self.commands.clone();
        options.expand_prompt = Some(Arc::new(move |prompt| commands.expand(prompt)));
        // The chats belong to the pool, so they only borrow it.
        let pool = Arc::downgrade(&self.pool);
        options.take_summary_context =
            Some(Arc::new(move |id| pool.upgrade()?.take_summary_context(id)));
        options
    }
}
