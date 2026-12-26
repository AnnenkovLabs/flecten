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

/// The settings of a new install.
pub fn default_config() -> HarnessConfig {
    HarnessConfig::default()
}
