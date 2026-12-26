//! Providers and what is made from the model of a chat.

use std::sync::Arc;
use std::time::Duration;

use fl_agent_services::{
    MakeProvider, MakeReadTool, MakeTranslator, configured_provider, session_model_options,
    usage_price, validate_model_choice,
};
use fl_app_config::config_secrets;
use fl_base::{Result, task};
use fl_config::{FailoverConfig, HarnessConfig, max_output_tokens, with_model_choice};
use fl_events::Event;
use fl_loop::translation::TranslationClient;
use fl_policy::Protection;
use fl_ports::{ModelBinder, ModelProvider, PermissionEngine, SessionOptions, SessionPool};
use fl_proto::model_choice::ModelChoice;
use fl_provider_runtime::ProviderRegistry;
use fl_skills::{Skill, SkillAccess, SkillModel};

use super::host::Configured;
use crate::live::Live;
use fl_mcp_host::AppExtensions;

/// The providers of the settings, whose requests never carry a known secret.
pub(crate) fn provider_registry() -> ProviderRegistry {
    ProviderRegistry::new(Arc::new(|config: &HarnessConfig| {
        let settings = serde_json::to_value(config).unwrap_or_default();
        Arc::new(Protection::new(&settings))
    }))
}

pub(crate) fn provider_maker(registry: ProviderRegistry) -> MakeProvider {
    Arc::new(move |config, id| Ok(registry.create_provider(config, id)?.provider))
}

pub(crate) fn translator_maker() -> MakeTranslator {
    Arc::new(|provider, timeout_ms, max_tokens| {
        let timeout = Duration::from_millis(timeout_ms);
        Arc::new(TranslationClient::new(provider, timeout, Some(max_tokens)))
    })
}

pub(crate) fn read_tool_maker() -> MakeReadTool {
    Arc::new(fl_tools_fs::read_tool)
}

/// The provider of the settings. A command that prints a key may run, so this leaves the async
/// threads.
pub(crate) async fn configured(
    config: Arc<HarnessConfig>,
    make: MakeProvider,
) -> Result<Configured> {
    let read = move || {
        let (provider, error) = configured_provider(&config, &make);
        Ok(Configured { provider, error })
    };
    task::blocking("provider", Box::new(read)).await
}

/// Models that lines choose for their chats.
pub(crate) struct Binder(pub MakeProvider);

impl ModelBinder for Binder {
    fn provider(&self, config: &HarnessConfig) -> Arc<dyn ModelProvider> {
        configured_provider(config, &self.0).0
    }

    fn apply(&self, config: &HarnessConfig, options: &mut SessionOptions) {
        session_model_options(&Arc::new(config.clone()), &self.0, None).apply(options);
    }
}

/// What the choice of skills and their cards need.
pub(crate) struct SkillPorts {
    pub config: Live<Arc<HarnessConfig>>,
    pub extensions: Live<AppExtensions>,
    pub permissions: Arc<dyn PermissionEngine>,
    pub make: MakeProvider,
    pub pool: Arc<dyn SessionPool>,
}

impl SkillAccess for SkillPorts {
    fn config(&self) -> Arc<HarnessConfig> {
        self.config.get()
    }

    fn skills(&self) -> Arc<Vec<Skill>> {
        Arc::new(self.extensions.get().skills.skills.clone())
    }

    fn permissions(&self) -> Arc<dyn PermissionEngine> {
        self.permissions.clone()
    }

    fn model(&self, config: &HarnessConfig, choice: Option<&ModelChoice>) -> Result<SkillModel> {
        let mut config = match choice {
            Some(choice) => {
                validate_model_choice(config, choice)?;
                with_model_choice(config, choice)
            }
            None => config.clone(),
        };
        config.failover = FailoverConfig {
            enabled: false,
            providers: Vec::new(),
            ..config.failover
        };
        Ok(SkillModel {
            provider: (self.make)(&config, None)?,
            provider_id: config.provider.clone(),
            model: config.model.clone(),
            reasoning: config.reasoning,
            variant: config.variant.clone(),
            max_output_tokens: max_output_tokens(&config),
            price: Some(usage_price(&config)),
        })
    }

    fn secrets(&self, config: &HarnessConfig) -> Vec<String> {
        config_secrets(config)
    }

    fn publish(&self, event: Event) {
        self.pool.publish(event);
    }
}
