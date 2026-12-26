//! What the app builds around its sessions: the parts that follow from the settings, the models of
//! the chats, the small background requests, and the subagents.

use std::sync::Arc;

use fl_base::Result;
use fl_config::HarnessConfig;
use fl_ports::{ModelProvider, Tool};

mod command_events;
mod completion;
mod config;
mod lru;
mod model_options;
mod prompt_stability;
mod run_spend;
mod session_models;
mod small_tasks;
mod subagent_child;
mod subagent_models;
mod subagent_report;
mod subagent_sandbox;
mod subagent_session;
mod subagents;
mod system_prompt;
mod title_context;
mod translation;
mod vision;

pub use command_events::{ShellCommand, extract_shell_command};
pub use completion::{Completion, CompletionRequest, complete};
pub use config::{
    approval_timeout, context_limits, has_configured_hooks, loop_limits, run_budgets, tool_limits,
    usage_price,
};
pub use model_options::{
    SessionModelOptions, choose_model, configured_provider, session_model_options,
    session_model_tools,
};
pub use prompt_stability::PromptStability;
pub use run_spend::{RunSpend, Spend};
pub use session_models::{ConfigSource, SessionModels, validate_model_choice};
pub use small_tasks::{SmallTasks, clean_small_task_output};
pub use subagent_child::{ChildRuntime, subagent_child_runner};
pub use subagent_models::{subagent_model_config, subagent_model_factory};
pub use subagent_report::{ReportInput, format_subagent_report};
pub use subagent_sandbox::{
    ChildFolder, SubagentIsolation, inherited_folder, isolate_subagent, note_sandbox,
    wants_isolation,
};
pub use subagents::{app_subagents, subagent_tool_catalog};
pub use system_prompt::{SystemPrompt, SystemPromptInput, system_prompt};
pub use title_context::{
    TitleContext, build_title_input, collect_title_context, is_user_prompt_start,
};
pub use translation::{MakeTranslator, Translation};
pub use vision::{Vision, vision_target};

/// The provider of a configuration; with an id, that one instead of the chosen one.
pub type MakeProvider =
    Arc<dyn Fn(&HarnessConfig, Option<&str>) -> Result<Arc<dyn ModelProvider>> + Send + Sync>;

/// The `read` tool; `true` leaves images out of it, for a model that cannot see them.
pub type MakeReadTool = Arc<dyn Fn(bool) -> Arc<dyn Tool> + Send + Sync>;
