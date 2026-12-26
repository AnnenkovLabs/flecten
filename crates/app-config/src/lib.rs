//! The settings as the running app uses them: secrets hidden from and restored for the settings
//! screen, provider checks and model refresh, sign-in, and the parts of a session that follow from
//! the settings.

mod access;
mod actualize;
mod auto_refresh;
mod chatgpt_service;
mod image_ops;
mod image_secrets;
mod model_families;
mod model_listing;
mod provider_commands;
mod provider_ops;
mod provider_state;
mod reconcile;
mod recovery;
mod refresh_merge;
mod sandbox_session;
mod secret_collect;
mod secret_draft;
mod secret_mask;
mod secret_merge;
mod service_policy;
mod shell_checkpoints;
mod tool_search_section;
mod web_search_ops;
mod web_search_secrets;

pub use access::config_with_access_mode;
pub use actualize::Actualized;
pub use auto_refresh::{ProviderAutoRefresh, RefreshReport};
pub use chatgpt_service::{ChatGptService, ChatGptSettings, forget_removed_chatgpt, open_chatgpt};
pub use fl_config::{
    context_window, cost_of, input_modalities, max_output_tokens, model_context, model_of,
};
pub use image_ops::image_models;
pub use image_secrets::image_service_views;
pub use model_families::{hydrate_active_model, hydrate_models, mark_model_families};
pub use provider_commands::{ProviderTestTarget, parse_provider_test_command};
pub use provider_ops::{CatalogSummary, ProviderOps, ProviderTarget};
pub use provider_state::{
    ProviderKeySource, ProviderView, ProviderViewModel, describe_provider_error, git_branch,
    provider_view, unconfigured_provider,
};
pub use reconcile::{pick_fallback_model, reconcile_provider_models};
pub use recovery::{RecoveredRun, Recovery, ResumedSessions, resume_interrupted_sessions};
pub use sandbox_session::{ChatSandboxes, SandboxSession, sandbox_section, sandbox_session};
pub use secret_collect::{config_secrets, provider_secrets, redact_provider_error, redact_secrets};
pub use secret_draft::draft_provider_config;
pub use secret_mask::{SECRET_MASK, sanitize, sanitize as sanitize_config};
pub use secret_merge::merge_secrets;
pub use service_policy::{
    KineticRunFlags, SandboxStatus, kinetic_run_flags, os_sandbox_for, permission_rules, same_rule,
    sandbox_for, sandbox_status,
};
pub use shell_checkpoints::{
    ShellCheckpointState, ShellSnapshotStatus, ShellSnapshots, prune_checkpoints,
    shell_checkpoints_for,
};
pub use tool_search_section::{TOOL_SEARCH_SECTION_ID, tool_search_section};
pub use web_search_ops::{
    WebSearchCheck, WebSearchCommand, WebSearchTester, parse_web_search_test_command,
    run_web_search_test,
};
pub use web_search_secrets::web_search_provider_views;
