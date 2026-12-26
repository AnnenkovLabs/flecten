//! What the window shows of the project: folder, model, extensions, safety and spend.

use std::path::Path;
use std::sync::PoisonError;

use fl_app_config::{
    ProviderView, SandboxStatus, ShellCheckpointState, git_branch, image_service_views,
    provider_view, sandbox_status, web_search_provider_views,
};
use fl_base::paths::{ProjectTrust, UpdateSettings};
use fl_base::{Result, env};
use fl_config::{
    HarnessConfig, SecretBackend, UiConfig, config_path, context_window, max_output_tokens,
    secret_backend,
};
use fl_events::mcp_status::McpServerStatus;
use fl_events::prompt_stamp::PromptStamp;
use fl_observability::configured_access_mode;
use fl_proto::access_mode::ActiveAccessMode;
use fl_proto::image_generation::ImageServiceInfo;
use fl_proto::onboarding::{OnboardingState, is_onboarding_required};
use fl_proto::reasoning_effort::ReasoningEffort;
use fl_proto::web_search::{WebSearchProviderId, WebSearchProviderInfo};
use fl_skills::SkillDiagnostic;
use serde::Serialize;

use super::AppService;

/// The search providers and which of them answers.
#[derive(Debug, Clone, Serialize)]
pub struct WebSearchInfo {
    pub provider: WebSearchProviderId,
    pub providers: Vec<WebSearchProviderInfo>,
}

/// The skills of the project.
#[derive(Debug, Clone, Serialize)]
pub struct SkillsInfo {
    pub count: usize,
    pub names: Vec<String>,
    pub diagnostics: Vec<SkillDiagnostic>,
}

/// The connected servers.
#[derive(Debug, Clone, Serialize)]
pub struct McpInfo {
    pub tools: usize,
    pub servers: Vec<McpServerStatus>,
}

/// The saved memory.
#[derive(Debug, Clone, Serialize)]
pub struct MemoryInfo {
    pub records: usize,
}

/// The state of an open project as the window shows it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub cwd: String,
    /// `None` for chats without a project.
    pub project_root: Option<String>,
    pub config_path: String,
    pub project: String,
    pub branch: String,
    pub user: String,
    pub provider: String,
    pub model: String,
    pub context_window: u64,
    pub max_output_tokens: u64,
    pub ui: UiConfig,
    pub update: UpdateSettings,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<ReasoningEffort>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
    pub secret_backend: &'static str,
    pub trust_required: bool,
    pub trust_accepted: bool,
    pub trust_state: ProjectTrust,
    pub providers: Vec<ProviderView>,
    pub web_search: WebSearchInfo,
    pub images: Vec<ImageServiceInfo>,
    pub skills: SkillsInfo,
    pub mcp: McpInfo,
    pub sandbox: SandboxStatus,
    pub access_mode: ActiveAccessMode,
    pub memory: MemoryInfo,
    /// Version, hash and budget of the system prompt the next run uses.
    pub system: PromptStamp,
    pub shell_checkpoints: ShellCheckpointState,
    pub onboarding_required: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config_error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn name_of(root: &Path) -> String {
    root.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn needs_onboarding(config: &HarnessConfig) -> bool {
    let is_off = |name| env::product(name).as_deref() == Some("1");
    let state = OnboardingState {
        completed: config.onboarding.completed,
        completed_steps: config.onboarding.completed_steps.clone(),
    };
    is_onboarding_required(Some(&state)) && !is_off("SKIP_ONBOARDING") && !is_off("SMOKE")
}

impl AppService {
    /// The state of the project with the model and the spend of a chat, by default those of the
    /// chat in front. Reads small files.
    pub fn info(&self, session_id: Option<&str>) -> Result<AppInfo> {
        let state = &self.state;
        let config = state.models.apply(&self.config(), session_id);
        let root = match self.lines {
            Some(_) => Some(self.cwd()),
            None => self.project_root(),
        };
        let chat = session_id
            .map(str::to_owned)
            .or_else(|| self.pool.focused());
        let cost = chat.and_then(|id| {
            let spend = self.spend.lock().unwrap_or_else(PoisonError::into_inner);
            spend.get(&id).and_then(|spend| spend.cost)
        });
        let (search, searches) = web_search_provider_views(config.web_search.as_ref());
        let extensions = self.extensions.get();
        let servers = extensions.mcp.as_ref();
        let explicit = env::product("CONFIG");
        let trust = state.trust.get();
        Ok(AppInfo {
            cwd: text(self.cwd()),
            project_root: root.map(text),
            config_path: text(&config_path(self.cwd(), explicit.as_deref().map(Path::new))),
            project: root.map(name_of).unwrap_or_default(),
            branch: root.map(git_branch).unwrap_or_default(),
            user: env::text("USER")
                .or_else(|| env::text("USERNAME"))
                .unwrap_or_else(|| "you".to_owned()),
            provider: config.provider.clone(),
            model: config.model.clone(),
            context_window: context_window(&config),
            max_output_tokens: max_output_tokens(&config),
            ui: config.ui,
            update: UpdateSettings::normalize(&serde_json::to_value(&config.update)?),
            reasoning: config.reasoning,
            variant: config.variant.clone().filter(|variant| !variant.is_empty()),
            secret_backend: match secret_backend() {
                SecretBackend::Keychain => "keychain",
                SecretBackend::File => "file",
            },
            trust_required: state.project_root.is_some(),
            trust_accepted: state.project_root.is_none() || trust == ProjectTrust::Trusted,
            trust_state: trust,
            providers: config
                .providers
                .iter()
                .map(|(id, provider)| {
                    provider_view(id, provider, *id == config.provider, &config.model)
                })
                .collect(),
            web_search: WebSearchInfo {
                provider: search,
                providers: searches,
            },
            images: image_service_views(&config),
            skills: SkillsInfo {
                count: extensions.skills.skills.len(),
                names: extensions
                    .skills
                    .skills
                    .iter()
                    .map(|skill| skill.name.clone())
                    .collect(),
                diagnostics: extensions.skills.diagnostics.clone(),
            },
            mcp: McpInfo {
                tools: servers.map_or(0, |mcp| mcp.tools().len()),
                servers: servers.map(|mcp| mcp.statuses()).unwrap_or_default(),
            },
            sandbox: sandbox_status(&config),
            access_mode: configured_access_mode(&config),
            memory: MemoryInfo {
                records: state.memory.count(),
            },
            system: (*state.prompt.get().stamp).clone(),
            shell_checkpoints: state.shell.state(),
            onboarding_required: needs_onboarding(&config),
            cost,
            config_error: state.provider.get().error,
            session_id: session_id.map(str::to_owned),
        })
    }
}
