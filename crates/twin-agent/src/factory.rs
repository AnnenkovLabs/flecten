//! Twin from the settings of a project.

use std::path::Path;
use std::sync::Arc;

use fl_agent_services::{
    ConfigSource, MakeProvider, loop_limits, session_model_options, tool_limits,
    validate_model_choice,
};
use fl_app_config::{config_secrets, os_sandbox_for};
use fl_base::{BoxFuture, Result};
use fl_config::{HarnessConfig, with_model_choice};
use fl_events::approval::PermissionPolicy;
use fl_exec::terminal_settings;
use fl_ports::ModelProvider;
use fl_proto::model_choice::ModelChoice;
use fl_session::SessionParts;

use crate::project::{ProjectTwin, TwinOptions};
use crate::target::TwinTarget;
use crate::tools::TwinToolSet;
use crate::watch::TwinAccess;

/// What the app gives to Twin.
#[derive(Clone)]
pub struct TwinDeps {
    /// The settings in force now.
    pub config: ConfigSource,
    /// The provider of the project, which every chat without its own model shares.
    pub provider: Arc<dyn Fn() -> Arc<dyn ModelProvider> + Send + Sync>,
    pub make_provider: MakeProvider,
    pub tools: TwinToolSet,
    pub parts: SessionParts,
}

fn target(deps: &TwinDeps, choice: Option<&ModelChoice>) -> Result<TwinTarget> {
    let base = (deps.config)();
    let (config, provider) = match choice {
        Some(choice) => {
            let config = Arc::new(with_model_choice(&base, choice));
            let provider = (deps.make_provider)(&config, None)?;
            (config, provider)
        }
        None => (base, (deps.provider)()),
    };
    Ok(TwinTarget {
        limits: tool_limits(&config),
        run_loop: loop_limits(&config),
        terminal: Some(terminal_settings(&config)?),
        model: session_model_options(&config, &deps.make_provider, Some(provider)),
    })
}

/// The model of the settings for Twin; without one it asks that of the project.
fn own_model(config: &HarnessConfig) -> Option<ModelChoice> {
    config.twin.as_ref()?.model.clone()
}

/// The limits of the project. They hold for Twin also when the sandbox of the chats is off.
fn access(config: &HarnessConfig, cwd: &Path) -> TwinAccess {
    let sandbox = &config.sandbox;
    let mut confined = config.clone();
    confined.sandbox.enabled = true;
    let limits = os_sandbox_for(&confined, cwd);
    TwinAccess {
        network: sandbox.allow_network && config.permissions.network != PermissionPolicy::Deny,
        denied_paths: limits
            .map(|limits| [limits.read_denied_paths, limits.closed_paths].concat())
            .unwrap_or_default(),
        env_allowlist: sandbox.env_allowlist.clone(),
    }
}

/// Opens Twin for the project in `cwd`.
pub fn create_twin(cwd: &Path, deps: TwinDeps) -> BoxFuture<'static, ProjectTwin> {
    ProjectTwin::open(options(cwd, deps))
}

fn options(cwd: &Path, deps: TwinDeps) -> TwinOptions {
    let config = deps.config.clone();
    let (tools, parts) = (deps.tools.clone(), deps.parts.clone());
    let (main, other) = (deps.clone(), deps);
    let (secrets, choices, limits, project) =
        (config.clone(), config.clone(), config, cwd.to_owned());
    TwinOptions {
        cwd: cwd.to_owned(),
        home: None,
        secrets: Arc::new(move || config_secrets(&secrets())),
        target: Arc::new(move |choice| {
            let own = own_model(&(main.config)());
            target(&main, choice.or(own.as_ref()))
        }),
        fallback: Arc::new(move || {
            own_model(&(other.config)())?;
            target(&other, None).ok()
        }),
        validate_choice: Arc::new(move |choice| validate_model_choice(&choices(), choice)),
        access: Arc::new(move || access(&limits(), &project)),
        tools,
        parts,
    }
}

#[cfg(test)]
mod tests;
