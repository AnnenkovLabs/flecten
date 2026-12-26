use fl_proto::hooks::HooksConfig;
use fl_proto::image_generation::ImagesConfig;
use fl_proto::reasoning_effort::ReasoningEffort;
use fl_proto::web_search::WebSearchConfig;
use fl_proto_services::lines::LinesSettings;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

use super::*;
use crate::env_overlay::EnvOverlay;

/// The settings of one profile or project, with every default filled in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct HarnessConfig {
    pub schema_version: u64,
    pub use_defaults: bool,
    pub permissions: PermissionsConfig,
    pub sandbox: SandboxConfig,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lines: Option<LinesSettings>,
    /// Only a server host reads it: how it names itself to the computers linked to it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server: Option<ServerConfig>,
    pub provider: String,
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<ReasoningEffort>,
    pub providers: IndexMap<String, ProviderConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice: Option<VoiceConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vr: Option<VrConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vision: Option<VisionConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub web_search: Option<WebSearchConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub images: Option<ImagesConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub small_tasks: Option<SmallTasksConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub twin: Option<TwinConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub translation: Option<TranslationConfig>,
    pub conversation: ConversationConfig,
    pub skills: SkillsConfig,
    pub failover: FailoverConfig,
    pub transport: TransportConfig,
    pub mcp: McpConfig,
    pub hooks: HooksConfig,
    pub terminal: TerminalConfig,
    pub checkpoints: CheckpointsConfig,
    pub sessions: SessionsConfig,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sandboxes: Option<SandboxesConfig>,
    pub budgets: BudgetsConfig,
    pub update: UpdateConfig,
    pub telemetry: TelemetryConfig,
    pub onboarding: OnboardingConfig,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modules: Option<ModulesConfig>,
    pub commands: DirsConfig,
    pub modes: DirsConfig,
    pub subagents: SubagentsConfig,
    pub ui: UiConfig,
    /// Zero uses the output limit of the selected model.
    pub max_output_tokens: u64,
    pub catalog: CatalogConfig,
    pub context: ContextConfig,
    #[serde(rename = "loop")]
    pub loop_: LoopConfig,
    pub tools: ToolsConfig,
    /// What the environment replaced for this process; saving writes the file's own values.
    #[serde(skip)]
    pub env: EnvOverlay,
}

impl Default for HarnessConfig {
    fn default() -> Self {
        HarnessConfig {
            schema_version: CONFIG_SCHEMA_VERSION,
            use_defaults: true,
            permissions: PermissionsConfig::default(),
            sandbox: SandboxConfig::default(),
            lines: None,
            server: None,
            provider: "openai".to_owned(),
            model: "gpt-5.1".to_owned(),
            variant: None,
            reasoning: None,
            providers: crate::defaults::builtin_providers(),
            voice: None,
            vr: None,
            vision: None,
            web_search: None,
            images: None,
            small_tasks: None,
            twin: None,
            translation: None,
            conversation: ConversationConfig::default(),
            skills: SkillsConfig {
                builtin: Some(true),
                ..SkillsConfig::default()
            },
            failover: FailoverConfig {
                enabled: false,
                providers: Vec::new(),
                retry_budget: Some(2),
                cooldown_ms: Some(30_000),
                failure_threshold: Some(3),
            },
            transport: TransportConfig::default(),
            mcp: McpConfig::default(),
            hooks: HooksConfig::default(),
            terminal: TerminalConfig::default(),
            checkpoints: CheckpointsConfig::default(),
            sessions: SessionsConfig::default(),
            sandboxes: None,
            budgets: BudgetsConfig::default(),
            update: UpdateConfig::default(),
            telemetry: TelemetryConfig::default(),
            onboarding: OnboardingConfig::default(),
            modules: None,
            commands: DirsConfig::default(),
            modes: DirsConfig::default(),
            subagents: SubagentsConfig::default(),
            ui: UiConfig::default(),
            max_output_tokens: 0,
            catalog: CatalogConfig::default(),
            context: ContextConfig::default(),
            loop_: LoopConfig::default(),
            tools: ToolsConfig::default(),
            env: EnvOverlay::default(),
        }
    }
}

/// What the headset client may set.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct VrConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scene: Option<fl_proto::model_choice::ModelChoice>,
}
