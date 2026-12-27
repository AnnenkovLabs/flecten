//! Settings: their shape and defaults, loading and saving, stored keys, and the pure questions
//! that several crates ask of them.

mod choice;
mod credential;
mod data_directory;
mod defaults;
mod env_overlay;
mod keychain;
mod load;
mod mcp_secrets;
mod migrate;
mod modalities;
mod notes;
mod parse;
mod path;
mod preserve;
mod reasoning;
mod sandbox_paths;
mod save;
mod schema;
mod secrets;
mod select;
mod small_tasks;
mod system_proxy;
mod terminal_env;
mod validate;

pub use choice::{model_choice_error, with_model_choice};
pub use credential::{
    Service, ServiceKind, bind_provider_credential, bind_service_credential,
    read_provider_credential, read_service_credential,
};
pub use data_directory::{has_data_directory, link_data_directory, migrate_data_directory};
pub use defaults::{builtin_providers, default_config};
pub use env_overlay::{EnvOverlay, LoadEnv};
pub use keychain::{mac_keychain_password, mac_keychain_store_command};
pub use load::{load_config, load_config_with};
pub use mcp_secrets::{
    has_mcp_secrets, mcp_destination, mcp_secret_name, restore_mcp_secrets, take_mcp_secrets,
};
pub use migrate::migrate_config;
pub use modalities::{
    audio_types, context_window, cost_of, input_modalities, max_output_tokens, model_context,
    model_of, priced_model,
};
pub use notes::{
    ModelAddress, ModelNote, connected_models, find_note, model_notes, model_notes_text, note_for,
};
pub use parse::{parse_config, parse_provider_config, validate_config};
pub use path::{CONFIG_FILE, config_path, profile_path};
pub use reasoning::{reasoning_levels, reasoning_mode};
pub use sandbox_paths::denied_path_prefixes;
pub use save::{SaveOptions, save_config, save_config_with};
pub use schema::*;
pub use secrets::{
    SecretBackend, Secrets, load_secrets, save_secrets, secret_backend, secrets_path,
    set_secret_backend, wait_for_secret_writes,
};
pub use select::{infer_provider, parse_address, provider_config};
pub use small_tasks::{SmallTasksTarget, choice_target, small_tasks_target};
pub use system_proxy::{ProxyChoice, system_proxy};
pub use terminal_env::{
    CONTAINER_TOOLCHAIN_ENV, default_terminal_env_allowlist, default_terminal_shell,
    full_terminal_env_allowlist,
};
pub use validate::{is_language_tag, validate_model};
