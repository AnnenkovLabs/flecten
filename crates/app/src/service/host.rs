//! The app as its parts see it. They are made before the app is whole, so they reach it through a
//! link that is closed last.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock, Weak};

use fl_app_config::{ChatGptSettings, permission_rules};
use fl_base::{BoxFuture, Error, Result};
use fl_config::HarnessConfig;
use fl_events::approval::{PermissionAction, PermissionPolicy, PermissionRequest, ToolSafety};
use fl_mcp_host::{AppExtensions, ExtensionApp};
use fl_policy::{RuleEngine, RuleEngineOptions};
use fl_ports::{ConfigChange, ConfigHost, ModelProvider, PermissionEngine};
use fl_skills::SkillCards;
use serde_json::Value;

use super::AppService;
use crate::live::Live;

/// The app, once it is whole and while it lives.
#[derive(Clone, Default)]
pub(crate) struct Link(Arc<OnceLock<Weak<AppService>>>);

impl Link {
    pub fn close(&self, app: &Arc<AppService>) {
        let _ = self.0.set(Arc::downgrade(app));
    }

    pub fn app(&self) -> Option<Arc<AppService>> {
        self.0.get()?.upgrade()
    }

    pub fn need(&self) -> Result<Arc<AppService>> {
        self.app()
            .ok_or_else(|| Error::internal("The app is not open."))
    }
}

/// The provider of the settings, or a stand-in with the reason it cannot run.
#[derive(Clone)]
pub(crate) struct Configured {
    pub provider: Arc<dyn ModelProvider>,
    pub error: Option<String>,
}

/// The settings with the app around them.
pub(crate) struct AppHost {
    pub cwd: PathBuf,
    pub config: Live<Arc<HarnessConfig>>,
    pub provider: Live<Configured>,
    pub link: Link,
}

impl ConfigHost for AppHost {
    fn cwd(&self) -> PathBuf {
        self.cwd.clone()
    }

    fn config(&self) -> Arc<HarnessConfig> {
        self.config.get()
    }

    fn commit(
        &self,
        change: ConfigChange,
        clear_secrets: Vec<String>,
    ) -> BoxFuture<'static, Result<()>> {
        let link = self.link.clone();
        Box::pin(async move { link.need()?.commit(change, clear_secrets).await })
    }
}

impl ChatGptSettings for AppHost {
    fn broken(&self) -> Option<String> {
        self.provider.get().error
    }
}

/// The extensions of the project with the app around them.
pub(crate) struct ExtensionHost {
    pub host: Arc<AppHost>,
    pub extensions: Live<AppExtensions>,
    pub cards: SkillCards,
}

impl ConfigHost for ExtensionHost {
    fn cwd(&self) -> PathBuf {
        self.host.cwd()
    }

    fn config(&self) -> Arc<HarnessConfig> {
        self.host.config()
    }

    fn commit(
        &self,
        change: ConfigChange,
        clear_secrets: Vec<String>,
    ) -> BoxFuture<'static, Result<()>> {
        self.host.commit(change, clear_secrets)
    }
}

impl ExtensionApp for ExtensionHost {
    fn extensions(&self) -> AppExtensions {
        self.extensions.get()
    }

    fn refresh(&self) -> BoxFuture<'static, Result<()>> {
        let link = self.host.link.clone();
        Box::pin(async move { link.need()?.refresh(false, None).await })
    }

    fn runs_unasked(&self, tool: &str) -> bool {
        let options = RuleEngineOptions {
            rules: permission_rules(&self.config()),
            ..RuleEngineOptions::default()
        };
        let request = PermissionRequest {
            safety: Some(ToolSafety::Unbounded),
            ..PermissionRequest::new(PermissionAction::Mcp, tool, &self.cwd().to_string_lossy())
        };
        RuleEngine::new(options, None, None).check(&request).policy == PermissionPolicy::Allow
    }

    fn reload_skills(&self) -> BoxFuture<'static, Result<Value>> {
        let link = self.host.link.clone();
        Box::pin(async move { link.need()?.reload_skills().await })
    }

    fn skill_cards(&self) -> SkillCards {
        self.cards.clone()
    }
}
