use fl_base::json::js_f64_opt;
pub use fl_base::paths::{GithubRepo, UpdateChannel};
use fl_proto::model_choice::ModelChoice;
use fl_proto::onboarding::OnboardingStepId;
use fl_proto::str_enum;
use indexmap::IndexMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

str_enum!(SendShortcut { Enter = "enter", ModifierEnter = "modifier-enter" });
str_enum!(FollowUpBehavior { Queue = "queue", Steer = "steer" });

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ServerConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FailoverTarget {
    pub provider: String,
    pub model: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FailoverConfig {
    pub enabled: bool,
    pub providers: Vec<FailoverTarget>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_budget: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cooldown_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure_threshold: Option<u64>,
}

impl Default for FailoverConfig {
    fn default() -> Self {
        FailoverConfig {
            enabled: true,
            providers: Vec::new(),
            retry_budget: None,
            cooldown_ms: None,
            failure_threshold: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PortRange {
    pub min: u64,
    pub max: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TerminalConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shell: Option<String>,
    pub scrollback: u64,
    /// Default wait of a foreground command.
    pub command_timeout_ms: u64,
    pub job_wait_ms: u64,
    /// Background jobs are stopped after this time; unset means no limit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job_timeout_ms: Option<u64>,
    pub ansi: bool,
    pub notify_on_exit: bool,
    /// The environment of terminals and jobs; the sandbox allowlist when unset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub env_allowlist: Option<Vec<String>>,
    pub max_processes: u64,
    pub max_memory_mb: u64,
    /// `Some(None)` is an explicit `null`: no port range.
    #[serde(
        deserialize_with = "fl_proto::check::some",
        skip_serializing_if = "Option::is_none"
    )]
    pub ports: Option<Option<PortRange>>,
}

impl Default for TerminalConfig {
    fn default() -> Self {
        TerminalConfig {
            shell: None,
            scrollback: 1000,
            command_timeout_ms: 120_000,
            job_wait_ms: 30_000,
            job_timeout_ms: None,
            ansi: true,
            notify_on_exit: true,
            env_allowlist: None,
            max_processes: 512,
            max_memory_mb: 4096,
            ports: None,
        }
    }
}

/// Undo for shell commands and how long checkpoints are kept.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CheckpointsConfig {
    pub shell: bool,
    pub max_files: u64,
    pub max_megabytes: u64,
    pub keep: u64,
    pub max_age_days: u64,
}

impl Default for CheckpointsConfig {
    fn default() -> Self {
        CheckpointsConfig {
            shell: true,
            max_files: 2000,
            max_megabytes: 128,
            keep: 500,
            max_age_days: 14,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionsConfig {
    pub retention_days: u64,
    pub max_sessions: u64,
    pub trash_days: u64,
    /// Tasks that may run at the same time.
    pub max_concurrent: u64,
    /// Resume a run that a crash interrupted, once.
    pub auto_resume: bool,
}

impl Default for SessionsConfig {
    fn default() -> Self {
        SessionsConfig {
            retention_days: 30,
            max_sessions: 100,
            trash_days: 7,
            max_concurrent: 4,
            auto_resume: true,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SandboxesConfig {
    /// Folder for sandbox worktrees.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub root: Option<String>,
    /// Every subagent that can write works in its own git worktree.
    pub subagents: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BudgetsConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u64>,
    #[serde(serialize_with = "js_f64_opt", skip_serializing_if = "Option::is_none")]
    pub max_cost_usd: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_wall_clock_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UpdateConfig {
    pub channel: UpdateChannel,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub feed_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "github")]
    pub github: Option<GithubRepo>,
    pub auto_check: bool,
    pub auto_download: bool,
    pub install_on_quit: bool,
}

fn github<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<GithubRepo>, D::Error> {
    #[derive(Deserialize)]
    struct Repo {
        owner: String,
        repo: String,
    }
    let repo = Option::<Repo>::deserialize(deserializer)?;
    Ok(repo.map(|r| GithubRepo {
        owner: r.owner,
        repo: r.repo,
    }))
}

impl Default for UpdateConfig {
    fn default() -> Self {
        UpdateConfig {
            channel: UpdateChannel::Beta,
            feed_url: None,
            github: None,
            auto_check: true,
            auto_download: true,
            install_on_quit: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TelemetryConfig {
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diagnostics: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
}

impl Default for TelemetryConfig {
    fn default() -> Self {
        TelemetryConfig {
            enabled: true,
            diagnostics: None,
            usage: None,
            endpoint: None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct OnboardingConfig {
    pub completed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_steps: Option<Vec<OnboardingStepId>>,
}

/// Extra folders to read from.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DirsConfig {
    pub dirs: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SubagentsConfig {
    pub dirs: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub models: Option<IndexMap<String, ModelChoice>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UiConfig {
    pub send_shortcut: SendShortcut,
    pub follow_up_behavior: FollowUpBehavior,
}

impl Default for UiConfig {
    fn default() -> Self {
        UiConfig {
            send_shortcut: SendShortcut::Enter,
            follow_up_behavior: FollowUpBehavior::Queue,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CatalogConfig {
    pub auto_refresh: bool,
    pub ttl_ms: u64,
}

impl Default for CatalogConfig {
    fn default() -> Self {
        CatalogConfig {
            auto_refresh: true,
            ttl_ms: 43_200_000,
        }
    }
}

fn warn_levels<S: Serializer>(levels: &[f64; 3], serializer: S) -> Result<S::Ok, S::Error> {
    #[derive(Serialize)]
    struct Level(#[serde(serialize_with = "fl_base::json::js_f64")] f64);
    levels.map(Level).serialize(serializer)
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ContextConfig {
    pub window: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub working_set_tokens: Option<u64>,
    pub reserve: u64,
    pub prompt_budget: u64,
    #[serde(serialize_with = "warn_levels")]
    pub compact_warn: [f64; 3],
    #[serde(serialize_with = "fl_base::json::js_f64")]
    pub output_budget_ratio: f64,
}

impl Default for ContextConfig {
    fn default() -> Self {
        ContextConfig {
            window: 200_000,
            working_set_tokens: None,
            reserve: 16_000,
            prompt_budget: 32_000,
            compact_warn: [70.0, 85.0, 95.0],
            output_budget_ratio: 0.1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LoopConfig {
    pub max_turns: u64,
    pub continuations: u64,
    pub parallel_tools: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step_reflection: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning_sandwich: Option<bool>,
}

impl Default for LoopConfig {
    fn default() -> Self {
        LoopConfig {
            max_turns: 0,
            continuations: 8,
            parallel_tools: true,
            step_reflection: None,
            reasoning_sandwich: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ToolsConfig {
    pub max_output_bytes: u64,
    pub max_output_lines: u64,
    pub bash_timeout_ms: u64,
    pub read_limit_lines: u64,
    pub retry_attempts: u64,
    pub retry_backoff_ms: u64,
    #[serde(serialize_with = "fl_base::json::js_f64")]
    pub output_budget_ratio: f64,
}

impl Default for ToolsConfig {
    fn default() -> Self {
        ToolsConfig {
            max_output_bytes: 50_000,
            max_output_lines: 2000,
            bash_timeout_ms: 120_000,
            read_limit_lines: 2000,
            retry_attempts: 1,
            retry_backoff_ms: 500,
            output_budget_ratio: 0.1,
        }
    }
}
