//! The shipped providers and settings.

use fl_proto::reasoning_effort::ThinkingParam;
use indexmap::IndexMap;

use crate::schema::*;

fn provider(name: &str, protocol: Protocol, url: &str, key_env: Option<&str>) -> ProviderConfig {
    ProviderConfig {
        name: Some(name.to_owned()),
        protocol,
        base_url: url.to_owned(),
        api_key_env: key_env.map(str::to_owned),
        ..ProviderConfig::default()
    }
}

fn chat(name: &str, url: &str, key_env: &str) -> ProviderConfig {
    provider(name, Protocol::OpenaiChat, url, Some(key_env))
}

fn thinking(base: ProviderConfig) -> ProviderConfig {
    ProviderConfig {
        reasoning_replay: ReasoningReplay::Always,
        thinking_param: ThinkingParam::Thinking,
        ..base
    }
}

fn alias(base: ProviderConfig) -> ProviderConfig {
    ProviderConfig {
        reasoning_replay: ReasoningReplay::Alias,
        ..base
    }
}

/// The shipped providers, in the order the settings list them.
pub fn builtin_providers() -> IndexMap<String, ProviderConfig> {
    let openai = provider(
        "OpenAI",
        Protocol::OpenaiResponses,
        "https://api.openai.com/v1",
        Some("OPENAI_API_KEY"),
    );
    let anthropic = provider(
        "Anthropic",
        Protocol::AnthropicMessages,
        "https://api.anthropic.com",
        Some("ANTHROPIC_API_KEY"),
    );
    let google = provider(
        "Google",
        Protocol::Gemini,
        "https://generativelanguage.googleapis.com/v1beta",
        Some("GEMINI_API_KEY"),
    );
    let openrouter = ProviderConfig {
        reasoning_replay: ReasoningReplay::Always,
        reasoning_details: ReasoningDetails::Always,
        ..chat(
            "OpenRouter",
            "https://openrouter.ai/api/v1",
            "OPENROUTER_API_KEY",
        )
    };
    let deepseek = thinking(chat(
        "DeepSeek",
        "https://api.deepseek.com",
        "DEEPSEEK_API_KEY",
    ));
    let moonshot = ProviderConfig {
        thinking_keep: ThinkingKeep::All,
        ..thinking(chat(
            "Moonshot AI",
            "https://api.moonshot.ai/v1",
            "MOONSHOT_API_KEY",
        ))
    };
    let zai = ProviderConfig {
        clear_thinking: ClearThinking::Keep,
        ..thinking(chat(
            "Z.AI",
            "https://api.z.ai/api/paas/v4",
            "ZHIPU_API_KEY",
        ))
    };
    let alibaba = ProviderConfig {
        thinking_param: ThinkingParam::EnableThinking,
        preserve_thinking: PreserveThinking::On,
        ..chat(
            "Alibaba",
            "https://dashscope-intl.aliyuncs.com/compatible-mode/v1",
            "DASHSCOPE_API_KEY",
        )
    };
    let groq = alias(chat(
        "Groq",
        "https://api.groq.com/openai/v1",
        "GROQ_API_KEY",
    ));
    let cerebras = alias(chat(
        "Cerebras",
        "https://api.cerebras.ai/v1",
        "CEREBRAS_API_KEY",
    ));
    let ollama = provider(
        "Ollama",
        Protocol::OpenaiChat,
        "http://127.0.0.1:11434/v1",
        None,
    );
    [
        ("openai", openai),
        ("anthropic", anthropic),
        ("google", google),
        ("openrouter", openrouter),
        ("deepseek", deepseek),
        ("moonshotai", moonshot),
        ("zai", zai),
        ("alibaba", alibaba),
        ("groq", groq),
        ("cerebras", cerebras),
        ("ollama", ollama),
    ]
    .into_iter()
    .map(|(id, config)| (id.to_owned(), config))
    .collect()
}

/// Lets a provider the user added at a known address speak its dialect: what it leaves to the app
/// is taken from the shipped entry.
pub(crate) fn fill_known(providers: &mut IndexMap<String, ProviderConfig>) {
    let shipped = builtin_providers();
    let unset = ProviderConfig::default();
    for (id, provider) in providers {
        let address = provider.base_url.trim_end_matches('/');
        let known = shipped
            .iter()
            .find(|(known, entry)| *known == id || entry.base_url == address)
            .map(|(_, entry)| entry)
            .filter(|entry| entry.protocol == provider.protocol);
        let Some(known) = known else { continue };
        fill(
            &mut provider.reasoning_replay,
            &known.reasoning_replay,
            &unset.reasoning_replay,
        );
        fill(
            &mut provider.reasoning_details,
            &known.reasoning_details,
            &unset.reasoning_details,
        );
        fill(
            &mut provider.thinking_param,
            &known.thinking_param,
            &unset.thinking_param,
        );
        fill(
            &mut provider.thinking_keep,
            &known.thinking_keep,
            &unset.thinking_keep,
        );
        fill(
            &mut provider.clear_thinking,
            &known.clear_thinking,
            &unset.clear_thinking,
        );
        fill(
            &mut provider.preserve_thinking,
            &known.preserve_thinking,
            &unset.preserve_thinking,
        );
    }
}

fn fill<T: Clone + PartialEq>(value: &mut T, known: &T, unset: &T) {
    if value == unset {
        *value = known.clone();
    }
}

/// Whether nobody set this entry up: it came with the app, has no key and no models. A local
/// server needs no key, so it counts as set up once it is the chosen one.
fn is_unused(id: &str, provider: &ProviderConfig, chosen: &str, keys: &[String]) -> bool {
    let key = provider.api_key_env.as_ref();
    builtin_providers()
        .get(id)
        .is_some_and(|shipped| shipped.base_url == provider.base_url)
        && provider.models.is_empty()
        && provider.api_key.is_none()
        && provider.sign_in.is_none()
        && provider.auth.is_none()
        && provider.headers.is_empty()
        && !key.is_some_and(|name| keys.contains(name))
        && (key.is_some() || id != chosen)
}

/// The providers that settings besides the main choice name.
fn named(config: &HarnessConfig) -> Vec<String> {
    let choices = [
        config.conversation.talker.as_ref(),
        config.conversation.worker.as_ref(),
        config.twin.as_ref().and_then(|twin| twin.model.as_ref()),
        config
            .skills
            .scout
            .as_ref()
            .and_then(|scout| scout.model.as_ref()),
    ];
    let subagents = config.subagents.models.iter().flatten();
    let choices = choices.into_iter().flatten();
    let choices = choices.chain(subagents.map(|(_, choice)| choice));
    let small = config.small_tasks.iter().map(|small| &small.provider);
    let failover = config.failover.providers.iter().map(|next| &next.provider);
    choices
        .map(|choice| &choice.provider)
        .chain(small)
        .chain(failover)
        .cloned()
        .collect()
}

/// Leaves only the providers somebody set up. When the chosen one goes, a provider with models
/// takes its place; with none left the choice stays as it was, for the provider added next.
pub(crate) fn drop_unused(config: &mut HarnessConfig, keys: &[String]) {
    let chosen = config.provider.clone();
    let named = named(config);
    config
        .providers
        .retain(|id, provider| named.contains(id) || !is_unused(id, provider, &chosen, keys));
    if config.providers.contains_key(&chosen) {
        return;
    }
    let next = config.providers.iter().find_map(|(id, provider)| {
        let model = provider.models.keys().next()?;
        Some((id.clone(), model.clone()))
    });
    if let Some((provider, model)) = next {
        (config.provider, config.model) = (provider, model);
        config.variant = None;
    }
}

/// The settings of a new install.
pub fn default_config() -> HarnessConfig {
    HarnessConfig::default()
}
