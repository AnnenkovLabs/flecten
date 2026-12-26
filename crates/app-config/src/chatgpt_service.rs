use std::path::Path;
use std::sync::Arc;

use fl_base::{Abort, Result};
use fl_config::{
    HarnessConfig, LoadEnv, ModelAutoRefresh, ModelConfig, Protocol, ProviderConfig, SignIn,
    VoiceConfig, VoiceEngine, profile_path,
};
use fl_ports::{ConfigHost, Subscription};
use fl_proto::chatgpt::{ChatGptPriority, ChatGptState};
use fl_provider_catalog::actualize_models;
use fl_provider_runtime::{
    CHATGPT_ENDPOINTS, ChatGptEndpoints, ChatGptPool, StoredAccount, chatgpt_pool,
    fetch_chatgpt_models,
};
use indexmap::IndexMap;

use crate::{pick_fallback_model, reconcile_provider_models};

const PROVIDER_ID: &str = "chatgpt";

/// The settings owner as sign-in needs it.
pub trait ChatGptSettings: ConfigHost {
    /// Why the current provider cannot run, if it cannot.
    fn broken(&self) -> Option<String>;
}

/// Opens the accounts, which live beside the saved config.
pub async fn open_chatgpt(cwd: &Path) {
    let profile = profile_path(None, &LoadEnv::current());
    let directory = profile.as_deref().and_then(Path::parent).unwrap_or(cwd);
    chatgpt_pool()
        .open(directory, ChatGptEndpoints::default())
        .await;
}

/// Removing the provider signs its accounts out.
pub async fn forget_removed_chatgpt(before: &HarnessConfig, after: &HarnessConfig) -> Result<()> {
    if before.providers.contains_key(PROVIDER_ID) && !after.providers.contains_key(PROVIDER_ID) {
        chatgpt_pool().clear().await?;
    }
    Ok(())
}

/// The settings after a sign-in: the provider, and what the person can use at once with it.
fn with_chatgpt(
    config: &HarnessConfig,
    models: IndexMap<String, ModelConfig>,
    broken: bool,
) -> HarnessConfig {
    let mut next = config.clone();
    if let Some(existing) = next.providers.get_mut(PROVIDER_ID) {
        existing.models = actualize_models(&existing.models, &models, None).models;
        existing.model_metadata_baseline = Some(models);
        reconcile_provider_models(&mut next, PROVIDER_ID);
    } else {
        let provider = ProviderConfig {
            name: Some("ChatGPT".to_owned()),
            protocol: Protocol::OpenaiResponses,
            base_url: format!("{}/codex", CHATGPT_ENDPOINTS.1),
            sign_in: Some(SignIn::Chatgpt),
            models: models.clone(),
            model_metadata_baseline: Some(models),
            model_auto_refresh: Some(ModelAutoRefresh {
                enabled: true,
                overwrite_manual: false,
            }),
            ..ProviderConfig::default()
        };
        next.providers.insert(PROVIDER_ID.to_owned(), provider);
    }
    let first = next
        .providers
        .get(PROVIDER_ID)
        .and_then(|p| pick_fallback_model(&p.models))
        .map(str::to_owned);
    if let Some(first) = first.filter(|_| broken) {
        next.provider = PROVIDER_ID.to_owned();
        next.model = first;
        next.variant = None;
    }
    let voice = next.voice.as_ref();
    let through_api = voice.and_then(|v| v.engine).unwrap_or(VoiceEngine::Api) == VoiceEngine::Api;
    if through_api && voice.is_none_or(|v| v.provider.is_empty()) {
        let voice = next.voice.get_or_insert_with(VoiceConfig::default);
        voice.provider = PROVIDER_ID.to_owned();
    }
    next
}

/// Sign-in with ChatGPT as Settings drives it.
#[derive(Clone)]
pub struct ChatGptService {
    host: Arc<dyn ChatGptSettings>,
    on_refresh: Arc<dyn Fn() + Send + Sync>,
}

impl ChatGptService {
    pub fn new(host: Arc<dyn ChatGptSettings>, on_refresh: Arc<dyn Fn() + Send + Sync>) -> Self {
        Self { host, on_refresh }
    }

    fn pool() -> &'static ChatGptPool {
        chatgpt_pool()
    }

    /// The accounts and the state of a sign-in; `refresh` asks for their limits first.
    pub async fn state(&self, refresh: bool) -> ChatGptState {
        if refresh {
            Self::pool().refresh_usage().await;
        }
        Self::pool().state()
    }

    async fn complete(self, account: StoredAccount, signal: Abort) -> Result<()> {
        let id = account.id.clone();
        Self::pool().add(account).await?;
        let models = fetch_chatgpt_models(Self::pool(), &signal, Some(&id)).await?;
        signal.check()?;
        let broken = self.host.broken().is_some();
        let change = move |current: &HarnessConfig| Ok(with_chatgpt(current, models, broken));
        self.host.commit(Box::new(change), Vec::new()).await?;
        (self.on_refresh)();
        Ok(())
    }

    /// Starts a sign-in in the browser; must be called inside a tokio runtime.
    pub fn login(&self) -> Result<ChatGptState> {
        let service = self.clone();
        Self::pool().login(Box::new(move |account, signal| {
            Box::pin(service.complete(account, signal))
        }))?;
        Ok(Self::pool().state())
    }

    /// Calls `listener` after every change of the accounts until the handle is dropped.
    pub fn subscribe(&self, listener: Arc<dyn Fn(&ChatGptState) + Send + Sync>) -> Subscription {
        Self::pool().subscribe(listener)
    }

    pub fn cancel_login(&self) -> ChatGptState {
        Self::pool().cancel_login();
        Self::pool().state()
    }

    pub async fn remove(&self, id: &str) -> Result<ChatGptState> {
        Self::pool().remove(id).await?;
        (self.on_refresh)();
        Ok(Self::pool().state())
    }

    pub async fn prioritize(&self, id: &str, priority: ChatGptPriority) -> Result<ChatGptState> {
        Self::pool().prioritize(id, priority).await?;
        Ok(Self::pool().state())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sign_in_adds_a_provider_that_can_be_used_at_once() {
        let mut before = fl_config::default_config();
        before.voice = None;
        let models = || {
            let model = ModelConfig {
                tools: Some(true),
                ..ModelConfig::default()
            };
            IndexMap::from([("gpt-test".to_owned(), model)])
        };
        let after = with_chatgpt(&before, models(), true);
        assert_eq!(
            (after.provider.as_str(), after.model.as_str()),
            ("chatgpt", "gpt-test")
        );
        assert_eq!(
            after.voice.as_ref().map(|v| v.provider.as_str()),
            Some("chatgpt")
        );
        let provider = &after.providers["chatgpt"];
        assert_eq!(provider.sign_in, Some(SignIn::Chatgpt));
        assert_eq!(provider.name.as_deref(), Some("ChatGPT"));

        // A chat that works and a chosen dictation stay as they are.
        before.voice = Some(VoiceConfig {
            provider: "openai".to_owned(),
            ..VoiceConfig::default()
        });
        let after = with_chatgpt(&before, models(), false);
        assert_eq!(
            (&after.provider, &after.model),
            (&before.provider, &before.model)
        );
        assert_eq!(after.voice.map(|v| v.provider).as_deref(), Some("openai"));
        assert!(after.providers.contains_key("chatgpt"));
    }
}
