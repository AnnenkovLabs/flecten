//! Wire and disk types shared by the runtime and the window, with their validation.

pub mod check;

pub mod access_mode;
pub mod actor;
pub mod agent_ui;
pub mod chatgpt;
pub mod compaction;
pub mod dictionary;
pub mod difficulty;
pub mod file_preview;
pub mod fresh_look;
pub mod hooks;
mod hooks_config;
mod hooks_events;
pub mod image_generation;
pub mod inline_images;
pub mod mcp;
pub mod message_branches;
pub mod model_choice;
pub mod model_draft;
pub mod model_identity;
pub mod model_name;
pub mod model_variants;
pub mod module_interface;
pub mod module_marketplace;
pub mod modules;
pub mod onboarding;
pub mod plan;
pub mod provider_protection;
pub mod provider_url;
pub mod question;
pub mod reasoning_effort;
pub mod session_state;
pub mod skills;
pub mod storage_migration;
pub mod subagents;
pub mod summary_interaction;
pub mod task_progress;
pub mod telemetry;
pub mod terminal;
pub mod theme;
pub mod vision;
pub mod web_search;
pub mod worker_assignment;

pub use check::{Issue, Validate};
