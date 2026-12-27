//! Changes of the settings and of the trust: saved first, then in force everywhere.

use std::path::Path;
use std::sync::Arc;

use fl_app_config::{forget_removed_chatgpt, hydrate_models, os_sandbox_for, sandbox_for};
use fl_base::foreign_git::set_git_trust;
use fl_base::paths::ProjectTrust;
use fl_base::{Abort, Error, Result, env};
use fl_config::{HarnessConfig, SaveOptions, load_config, save_config};
use fl_mcp_host::deferred_extensions;
use fl_policy::RuleEngineOptions;
use fl_ports::{ConfigChange, ExecutionBoundary};
use fl_session_host::LineOrigins;
use fl_store::project_trust::save_project_trust;

use super::models::configured;
use super::{AppInfo, AppService};
use crate::ports::lines_policy::ProjectLinesPolicy;
use crate::ports::permission_authority::permission_authority;

/// The settings of the project, or those of `FLECTEN_CONFIG`.
pub(super) async fn read_config(cwd: &Path) -> Result<Arc<HarnessConfig>> {
    let explicit = env::product("CONFIG").filter(|path| !path.is_empty());
    let config = load_config(cwd, explicit.as_deref().map(Path::new)).await?;
    Ok(Arc::new(config))
}

/// The rules of the settings, with what tasks of lines may do.
pub(super) async fn authority(
    cwd: &Path,
    config: &HarnessConfig,
    is_lines: bool,
    origins: &Arc<LineOrigins>,
) -> Result<RuleEngineOptions> {
    let lines = ProjectLinesPolicy::new(cwd, config, is_lines, origins.clone());
    Ok(RuleEngineOptions {
        lines: Some(Arc::new(lines)),
        ..permission_authority(cwd, config).await?
    })
}

pub(super) fn boundary(config: &HarnessConfig, cwd: &Path) -> ExecutionBoundary {
    ExecutionBoundary {
        sandbox: sandbox_for(config, cwd),
        os_sandbox: os_sandbox_for(config, cwd).map(Arc::new),
    }
}

impl AppService {
    /// Puts the settings in force in every part.
    async fn apply(self: &Arc<Self>) -> Result<()> {
        let (state, config) = (&self.state, self.config());
        let provider = configured(config.clone(), state.make.clone()).await?;
        state.provider.set(provider);
        let rules = authority(self.cwd(), &config, self.lines.is_some(), &self.origins).await?;
        state.permissions.replace_rules(rules);
        state.boundary.set(boundary(&config, self.cwd()));
        state.shell.configure(&config);
        self.refresh(false, None).await?;
        let state = state.clone();
        self.pool
            .update(Arc::new(move |id, options| state.apply(id, options)));
        Ok(())
    }

    async fn save(self: &Arc<Self>, next: HarnessConfig, clear_secrets: Vec<String>) -> Result<()> {
        let options = SaveOptions {
            clear_secrets,
            ..SaveOptions::default()
        };
        save_config(self.cwd(), &next, options).await?;
        let loaded = read_config(self.cwd()).await?;
        let config = hydrate_models(Arc::unwrap_or_clone(loaded), self.cwd()).await;
        let before = self.config();
        self.state.config.set(Arc::new(config));
        forget_removed_chatgpt(&before, &self.config()).await?;
        self.apply().await
    }

    /// Changes the settings once the changes before this one are in force. A change that gives the
    /// same settings writes nothing.
    pub(crate) async fn commit(
        self: &Arc<Self>,
        change: ConfigChange,
        clear_secrets: Vec<String>,
    ) -> Result<()> {
        let app = self.clone();
        let work = async move {
            let config = app.config();
            let next = change(&config)?;
            if next == *config {
                return Ok(());
            }
            app.save(next, clear_secrets).await
        };
        self.writes
            .run("settings", Box::pin(work), &Abort::new())
            .await
    }

    /// Like `commit`, but it also saves settings that are in force already: the file may say
    /// something else.
    pub(super) async fn save_always(
        self: &Arc<Self>,
        change: ConfigChange,
        clear_secrets: Vec<String>,
    ) -> Result<()> {
        let app = self.clone();
        let work = async move {
            let next = change(&app.config())?;
            app.save(next, clear_secrets).await
        };
        self.writes
            .run("settings", Box::pin(work), &Abort::new())
            .await
    }

    /// Takes the decision of the user about the folder.
    pub(crate) async fn set_trust(self: &Arc<Self>, trusted: bool) -> Result<AppInfo> {
        let Some(root) = self.state.project_root.clone() else {
            return self.info(None);
        };
        if trusted && self.state.trusted() {
            return self.info(None);
        }
        if !trusted
            && self
                .pool
                .activity()
                .iter()
                .any(|session| session.peek.running)
        {
            return Err(Error::invalid(
                "Stop running sessions before changing project trust.",
            ));
        }
        let trust = if trusted {
            ProjectTrust::Trusted
        } else {
            ProjectTrust::Untrusted
        };
        save_project_trust(self.cwd(), &root, trust)?;
        self.state.trust.set(trust);
        set_git_trust(self.cwd(), trusted).await;
        if !trusted {
            let extensions = self.extensions.get();
            extensions.dispose().await;
            self.extensions.set(deferred_extensions(
                (*extensions.skills).clone(),
                self.state.activations.clone(),
                Some(self.find_skills.clone()),
            ));
        }
        self.refresh(false, None).await?;
        self.info(None)
    }
}
