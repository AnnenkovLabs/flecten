//! A project that is open: every part of the harness for it, and what changes them together.

mod assemble;
mod browser;
mod commands;
mod commit;
pub(crate) mod dispose;
mod factory;
pub(crate) mod host;
mod info;
mod models;
mod open;
mod options;
mod parts;
mod prompt;
mod recover;
mod refresh;
mod session_options;
mod settings;

use crate::commands::VrScenes;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use fl_agent_services::{RunSpend, SmallTasks};
use fl_agent_tools::AgentHost;
use fl_app_config::{ChatGptService, ChatSandboxes, ProviderAutoRefresh, ProviderOps};
use fl_atlas::Atlas;
use fl_base::Serializer;
use fl_browser::BrowserService;
use fl_config::HarnessConfig;
use fl_conversation::{ChatParts, ChildAgents};
use fl_delegation::subagents::SubagentRegistry;
use fl_lines::LinesRuntime;
use fl_lines_github::GitHub;
use fl_mcp_host::{AppExtensions, ExtensionRuntime};
use fl_modules::ModuleService;
use fl_observability::DiagnosticsRuntime;
use fl_orchestration::ChatService;
use fl_ports::{SessionPool, SkillCardStorage, Subscription};
use fl_review::{ReviewService, VoiceService};
use fl_session_host::{LineOrigins, MessageBranches, SavedSessions, SessionStorage};
use fl_skills::SkillFinder;
use fl_twin_agent::ProjectTwin;
use fl_workspace::{GitService, IdeTerminal, PullService};
use tokio::task::JoinHandle;

pub use info::AppInfo;
pub(crate) use models::provider_registry;
pub use options::{AppOptions, LinePush, LinesOutput};
pub(crate) use settings::SettingsDraft;

use crate::live::Live;
use crate::tools::ToolCatalog;
use host::{AppHost, ExtensionHost};
use session_options::ChatSettings;

/// The home of Lines in this project.
#[derive(Clone)]
pub(crate) struct Home {
    pub runtime: Arc<LinesRuntime>,
    pub github: GitHub,
}

/// Source control of a project.
#[derive(Clone)]
pub(crate) struct SourceControl {
    pub git: GitService,
    pub pulls: PullService,
}

/// Every part of the harness for one project. It lives until `dispose`.
pub struct AppService {
    /// What the chats share, and what changes while the app runs.
    pub(crate) state: Arc<ChatSettings>,
    pub(crate) host: Arc<AppHost>,
    extension_app: Arc<ExtensionHost>,
    pub(crate) diagnostics: Arc<DiagnosticsRuntime>,
    pub(crate) extensions: Live<AppExtensions>,
    pub(crate) pool: Arc<dyn SessionPool>,
    pub(crate) origins: Arc<LineOrigins>,
    pub(crate) atlas: Arc<Atlas>,
    pub(crate) voice: VoiceService,
    pub(crate) vr: VrScenes,
    pub(crate) review: ReviewService,
    pub(crate) twin: Arc<ProjectTwin>,
    pub(crate) chatgpt: ChatGptService,
    pub(crate) providers: ProviderOps,
    pub(crate) small_tasks: Arc<SmallTasks>,
    pub(crate) saved: SavedSessions,
    pub(crate) branches: MessageBranches,
    pub(crate) sandboxes: Arc<ChatSandboxes>,
    /// Only where a person can open the chats that a chat leads.
    pub(crate) led: Option<Arc<ChatService>>,
    pub(crate) agent_host: Arc<AgentHost>,
    pub(crate) browser: Arc<BrowserService>,
    /// Only for a project.
    pub(crate) source: Option<SourceControl>,
    /// Only in the home of Lines.
    pub(crate) lines: Option<Home>,
    catalog: ToolCatalog,
    children: Arc<ChildAgents>,
    parts: ChatParts,
    spend: Arc<Mutex<RunSpend>>,
    provider_refresh: ProviderAutoRefresh,
    find_skills: SkillFinder,
    cards: Arc<dyn SkillCardStorage>,
    /// The types of subagents in force, for the settings screen.
    roles: Live<Arc<SubagentRegistry>>,
    repo_map_ready: AtomicBool,
    writes: Serializer,
    refreshes: Serializer,
    pruning: Mutex<Option<JoinHandle<()>>>,
    events: Mutex<Option<Subscription>>,
}

impl AppService {
    /// The folder of the project, or of the state of chats without one.
    pub fn cwd(&self) -> &Path {
        &self.state.cwd
    }

    /// `None` for chats without a project and in the home of Lines.
    pub fn project_root(&self) -> Option<&Path> {
        self.state.project_root.as_deref()
    }

    /// The settings in force now.
    pub fn config(&self) -> Arc<HarnessConfig> {
        self.state.config.get()
    }

    /// The open chats.
    pub fn sessions(&self) -> &Arc<dyn SessionPool> {
        &self.pool
    }

    /// Journals of the chats.
    pub fn logs(&self) -> &Arc<SessionStorage> {
        &self.state.logs
    }

    pub(crate) fn modules(&self) -> &Arc<ModuleService> {
        &self.state.modules
    }

    pub(crate) fn servers(&self) -> &Arc<ExtensionRuntime> {
        &self.state.servers
    }

    pub(crate) fn terminal(&self) -> &Arc<IdeTerminal> {
        &self.state.terminal
    }
}
