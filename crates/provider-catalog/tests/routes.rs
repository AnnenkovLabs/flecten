//! One service with a route per protocol, as OpenCode is.

use std::sync::Arc;

use fl_base::testing::temp_dir;
use fl_config::Protocol;
use fl_provider_catalog::{
    CatalogLoadOptions, DiscoverInput, actualize_models, discover_provider, find_model,
    load_models_dev, provider_from_catalog,
};
use serde_json::{Value, json};

use crate::support::{catalog_lock, ok, serve, status, write_cache};

const HOST: &str = "https://opencode.ai/inference/go";

/// The entry of the catalog with every route below `host`.
fn entry(host: &str) -> Value {
    let route = |npm: &str, path: &str| json!({"npm": npm, "api": format!("{host}/{path}")});
    json!({"opencode-go": {"id": "opencode-go", "name": "OpenCode Go", "env": ["OPENCODE_API_KEY"],
        "npm": "@ai-sdk/openai-compatible", "api": format!("{host}/openai/v1"), "models": {
        "glm-5.2": {"provider": {"api": format!("{host}/openai/v1")}},
        "minimax-m3": {"provider": route("@ai-sdk/anthropic", "anthropic/v1"),
            "limit": {"context": 200_000, "output": 16_384}},
        "gemini-4-argon": {"provider": route("@ai-sdk/google", "google/v1beta")},
        "gpt-5.6-luna": {"provider": route("@ai-sdk/openai", "openai/v1")},
    }}})
}

#[tokio::test]
async fn a_catalog_tells_the_route_of_every_model() {
    let _lock = catalog_lock().await;
    let dir = temp_dir();
    write_cache(&dir, "models-dev.json", &entry(HOST).to_string());
    let catalog = load_models_dev(&dir, CatalogLoadOptions::default()).await;
    let go = &catalog["opencode-go"];
    assert_eq!(
        (go.protocol, go.base_url.as_str()),
        (Protocol::OpenaiChat, &*format!("{HOST}/openai/v1"))
    );
    let routes = json!({"openai-chat": format!("{HOST}/openai/v1"), "openai-responses": format!("{HOST}/openai/v1"),
        "anthropic-messages": format!("{HOST}/anthropic/v1"), "gemini": format!("{HOST}/google/v1beta")});
    assert_eq!(
        serde_json::to_value(&go.protocol_base_urls).expect("json"),
        routes
    );
    let settings = provider_from_catalog(go);
    assert_eq!(
        serde_json::to_value(&settings.protocol_base_urls).expect("json"),
        routes
    );
    for (id, protocol) in [
        ("glm-5.2", None),
        ("minimax-m3", Some(Protocol::AnthropicMessages)),
        ("gemini-4-argon", Some(Protocol::Gemini)),
        ("gpt-5.6-luna", Some(Protocol::OpenaiResponses)),
    ] {
        assert_eq!(go.models[id].protocol, protocol, "{id}");
    }
    let own =
        find_model(&catalog, "minimax-m3", Some(&format!("{HOST}/openai/v1"))).expect("a model");
    assert_eq!(own.protocol, Some(Protocol::AnthropicMessages));
    // The route belongs to this service and not to every host with the model.
    let foreign =
        find_model(&catalog, "minimax-m3", Some("https://proxy.example/v1")).expect("a model");
    assert_eq!((foreign.context, foreign.protocol), (Some(200_000), None));
}

/// The key of the provider would go there with every request.
#[tokio::test]
async fn a_route_to_another_host_is_left_out() {
    let _lock = catalog_lock().await;
    let dir = temp_dir();
    let mut data = entry(HOST);
    data["opencode-go"]["models"]["minimax-m3"]["provider"]["api"] =
        json!("https://other.example/v1");
    write_cache(&dir, "models-dev.json", &data.to_string());
    let catalog = load_models_dev(&dir, CatalogLoadOptions::default()).await;
    let routes = serde_json::to_value(&catalog["opencode-go"].protocol_base_urls).expect("json");
    assert_eq!(routes.get("anthropic-messages"), None);
    assert!(routes.get("gemini").is_some());
}

#[tokio::test]
async fn discovery_asks_the_sibling_routes_of_a_known_service() {
    let _lock = catalog_lock().await;
    let dir = temp_dir();
    let base = serve(Arc::new(|line, _| match line {
        "GET /go/openai/v1/models" => ok(r#"{"data":[{"id":"glm-5.2"},{"id":"minimax-m3"}]}"#),
        "GET /go/anthropic/v1/models" => ok(r#"{"data":[{"id":"minimax-m3"}]}"#),
        "POST /go/openai/v1/chat/completions" | "POST /go/anthropic/v1/messages" => status(400),
        _ => status(404),
    }))
    .await;
    let mut data = entry(&format!("{base}/go"));
    let models = data["opencode-go"]["models"]
        .as_object_mut()
        .expect("models");
    models.retain(|id, _| id == "glm-5.2" || id == "minimax-m3");
    write_cache(&dir, "models-dev.json", &data.to_string());
    write_cache(&dir, "agent-one.json", r#"{"x":{}}"#);
    let input = DiscoverInput {
        base_url: format!("{base}/go/openai/v1"),
        ..Default::default()
    };
    let found = discover_provider(&dir, input).await.expect("discovery");
    assert_eq!(found.provider_name, "OpenCode Go");
    let messages = Some(Protocol::AnthropicMessages);
    assert_eq!(found.models["minimax-m3"].protocol, messages);
    let routes = serde_json::to_value(&found.protocol_base_urls).expect("json");
    assert_eq!(
        routes["anthropic-messages"],
        format!("{base}/go/anthropic/v1")
    );
    let mine =
        serde_json::from_value(json!({"minimax-m3": {"name": "MiniMax M3"}})).expect("models");
    let updated = actualize_models(&mine, &found.models, None);
    assert_eq!(updated.models["minimax-m3"].protocol, messages);
}

#[tokio::test]
async fn a_pasted_address_is_cut_and_the_fields_of_a_relay_are_read() {
    let _lock = catalog_lock().await;
    let dir = temp_dir();
    write_cache(&dir, "models-dev.json", r#"{"openai":{"models":{"g":{}}}}"#);
    write_cache(&dir, "agent-one.json", r#"{"x":{}}"#);
    let base = serve(Arc::new(|line, _| match line {
        "GET /v1/models" | "GET /v1/models?limit=1000" => ok(&json!({"data": [
            {"id": "kimi-k3.1-pro", "context_length": 200_000, "max_output_tokens": 1_048_576,
                "supports_thinking": true, "supports_vision": true, "supports_tool_use": true,
                "supportsPromptCache": true, "pricing": {"price_input_per_1m_usd": 0.6,
                    "price_output_per_1m_usd": 2.5, "price_cache_read_per_1m_usd": 0.1}},
            {"id": "Veo-3.1-Fast"}, {"id": "Nano-Banana-2"}, {"id": "gemini-3.1-flash-image"},
            {"id": "Qwen3-Embedding-4B"},
        ]})
        .to_string()),
        _ => status(404),
    }))
    .await;
    for (protocol, pasted) in [
        (Protocol::OpenaiChat, "/v1/chat/completions"),
        (Protocol::AnthropicMessages, "/v1"),
    ] {
        let input = DiscoverInput {
            protocol: Some(protocol),
            base_url: format!("{base}{pasted}"),
            ..Default::default()
        };
        let found = discover_provider(&dir, input).await.expect("discovery");
        assert_eq!(found.models.keys().collect::<Vec<_>>(), ["kimi-k3.1-pro"]);
        if protocol == Protocol::OpenaiChat {
            assert_eq!(found.base_url, format!("{base}/v1"));
            let model = serde_json::to_value(&found.models["kimi-k3.1-pro"]).expect("json");
            assert_eq!(
                (&model["context"], &model["output"]),
                (&json!(200_000), &json!(200_000))
            );
            for field in ["reasoning", "vision", "tools", "promptCache"] {
                assert_eq!(model[field], true, "{field}");
            }
            let price = json!({"input": 0.6, "output": 2.5, "cacheRead": 0.1});
            assert_eq!(model["cost"], price);
        }
    }
}
