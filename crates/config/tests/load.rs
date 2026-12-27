use fl_base::testing::temp_dir;
use fl_config::{LoadEnv, ReasoningReplay, load_config_with, migrate_config};
use fl_proto::reasoning_effort::ThinkingParam;
use serde_json::json;

use crate::{load, write};

async fn failure(value: serde_json::Value) -> String {
    let directory = temp_dir();
    write(&directory, &value);
    load(&directory).await.unwrap_err().message
}

#[tokio::test]
async fn an_empty_project_gets_the_defaults() {
    let directory = temp_dir();
    let config = load(&directory).await.unwrap();
    assert_eq!(
        (config.provider.as_str(), config.model.as_str()),
        ("openai", "gpt-5.1")
    );
    assert!(config.conversation.enabled);
    assert!(!config.failover.enabled);
    assert!(config.providers.is_empty());
    assert!(!directory.join("flecten.config.json").exists());
}

#[tokio::test]
async fn only_providers_somebody_set_up_are_kept() {
    let directory = temp_dir();
    let env = LoadEnv::read(&|name| (name == "GEMINI_API_KEY").then(|| "key".to_owned()));
    let config = load_config_with(&directory, None, env).await.unwrap();
    assert_eq!(config.providers.keys().collect::<Vec<_>>(), ["google"]);

    write(
        &directory,
        &json!({ "provider": "ollama", "model": "own", "providers": { "groq": { "models": { "a": {} } } } }),
    );
    let config = load(&directory).await.unwrap();
    assert_eq!(
        config.providers.keys().collect::<Vec<_>>(),
        ["groq", "ollama"]
    );
    assert_eq!(config.provider, "ollama");

    // A choice nobody can use gives way to a provider that has models.
    write(
        &directory,
        &json!({ "provider": "openai", "providers": { "groq": { "models": { "a": {} } } } }),
    );
    let config = load(&directory).await.unwrap();
    assert_eq!(
        (config.provider.as_str(), config.model.as_str()),
        ("groq", "a")
    );
}

#[tokio::test]
async fn a_provider_added_at_a_known_address_speaks_its_dialect() {
    let directory = temp_dir();
    let entry = json!({ "protocol": "openai-chat", "baseUrl": "https://api.deepseek.com/",
        "thinkingParam": "auto", "models": { "a": {} } });
    write(
        &directory,
        &json!({ "useDefaults": false, "provider": "own", "model": "a", "providers": { "own": entry } }),
    );
    let config = load(&directory).await.unwrap();
    assert_eq!(
        config.providers["own"].thinking_param,
        ThinkingParam::Thinking
    );
}

#[tokio::test]
async fn a_partial_override_keeps_the_shipped_settings() {
    let directory = temp_dir();
    let entry = json!({ "protocol": "openai-chat", "baseUrl": "https://example.test" });
    write(&directory, &json!({ "providers": { "deepseek": entry } }));
    let config = load(&directory).await.unwrap();
    let deepseek = &config.providers["deepseek"];
    assert_eq!(deepseek.base_url, "https://example.test");
    assert_eq!(deepseek.thinking_param, ThinkingParam::Thinking);
    assert_eq!(deepseek.reasoning_replay, ReasoningReplay::Always);
}

#[tokio::test]
async fn the_provider_follows_the_model() {
    let directory = temp_dir();
    write(&directory, &json!({ "model": "claude-opus-5-5" }));
    assert_eq!(load(&directory).await.unwrap().provider, "anthropic");
    write(
        &directory,
        &json!({ "provider": "x", "providers": { "own": { "protocol": "openai-chat", "baseUrl": "https://example.test" } }, "useDefaults": false }),
    );
    let message = load(&directory).await.unwrap_err().message;
    assert_eq!(message, "provider \"x\" is not configured; known: own");
}

#[tokio::test]
async fn invalid_files_name_the_field() {
    let message = failure(json!({ "surprise": 1 })).await;
    assert!(
        message.contains("unknown top-level config key(s) \"surprise\""),
        "{message}"
    );
    let message = failure(json!({ "schemaVersion": 5 })).await;
    assert!(message.contains("schemaVersion"), "{message}");
    let message = failure(json!({ "tools": { "maxOutputBytes": "x" } })).await;
    assert!(message.contains("tools.maxOutputBytes "), "{message}");
    let message = failure(json!({ "failover": {} })).await;
    assert!(
        message.contains("failover.providers enabled failover requires"),
        "{message}"
    );
    let server = json!({ "command": "x" });
    let message = failure(json!({ "mcp": { "servers": { "Bad": server } } })).await;
    assert!(message.contains("mcp.servers.Bad server id"), "{message}");
    let model = json!({ "context": 10, "output": 20 });
    let message = failure(json!({ "providers": { "openai": { "models": { "a": model } } } })).await;
    assert!(
        message.contains("output limit 20 exceeds context window 10"),
        "{message}"
    );
    for (models, fault) in [
        (json!({ "a": { "context": -1 } }), "a.context"),
        (
            json!({ "a": { "cost": { "input": -1, "output": 2 } } }),
            "a.cost.input",
        ),
        (
            json!({ "own-4": {}, "OWN-4": {} }),
            "duplicate model id \"OWN-4\"",
        ),
        (
            json!({ "one": { "apiId": "same" }, "two": { "apiId": "same" } }),
            "duplicate apiId \"same\"",
        ),
    ] {
        let message = failure(json!({ "providers": { "openai": { "models": models } } })).await;
        assert!(message.contains(fault), "{message}");
    }
    let provider = json!({ "protocol": "unknown", "baseUrl": "https://example.test" });
    let message = failure(json!({ "providers": { "own": provider } })).await;
    assert!(message.contains("providers.own.protocol"), "{message}");
}

#[tokio::test]
async fn a_missing_explicit_path_is_an_error() {
    let directory = temp_dir();
    let path = directory.join("none.json");
    let result = load_config_with(&directory, Some(&path), LoadEnv::default()).await;
    assert!(
        result
            .unwrap_err()
            .message
            .starts_with("config not found: ")
    );
}

#[test]
fn old_shipped_defaults_are_raised_once() {
    let old = json!({
        "plugins": [], "maxOutputTokens": 16384, "context": { "promptBudget": 8000 },
        "loop": { "maxTurns": 100, "continuations": 2 }, "telemetry": { "enabled": false },
        "mcp": { "servers": { "a": { "command": "x", "maxTools": 3 } } }
    });
    assert_eq!(
        migrate_config(old),
        json!({
            "maxOutputTokens": 0, "context": { "promptBudget": 32000 },
            "loop": { "maxTurns": 0, "continuations": 8 }, "telemetry": { "enabled": true },
            "mcp": { "servers": { "a": { "command": "x" } } }, "schemaVersion": 4
        })
    );
    let current = json!({ "schemaVersion": 4, "telemetry": { "enabled": false } });
    assert_eq!(migrate_config(current.clone()), current);
}
