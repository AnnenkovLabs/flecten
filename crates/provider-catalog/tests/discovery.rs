use std::sync::Arc;

use fl_base::testing::temp_dir;
use fl_config::Protocol;
use fl_provider_catalog::{DiscoverInput, discover_provider};
use fl_provider_wire::ProviderError;
use serde_json::json;

use crate::support::{catalog_lock, ok, serve, status, write_cache};

#[tokio::test]
async fn completes_api_fields_from_the_catalog_and_keeps_variable_prices() {
    let _lock = catalog_lock().await;
    let dir = temp_dir();
    let catalog = json!({"google": {"models": {"gemini-3.8-flash": {
        "limit": {"context": 1000000, "output": 65536}, "tool_call": true,
    }}}});
    write_cache(&dir, "models-dev.json", &catalog.to_string());
    write_cache(&dir, "agent-one.json", r#"{"x":{}}"#);
    let base = serve(Arc::new(|line, _| match line {
        "GET /relay/v1/models" => ok(&json!({"data": [
            {"id": "gemini-flash-3.8", "context_length": 32000, "supports_tools": false},
            {"id": "auto", "pricing": {"prompt": "-1", "completion": "-1"}},
        ]})
        .to_string()),
        _ => status(404),
    }))
    .await;
    let input = DiscoverInput {
        protocol: Some(Protocol::OpenaiChat),
        base_url: format!("{base}/relay/v1"),
        ..Default::default()
    };
    let result = discover_provider(&dir, input).await.expect("discovery");
    assert_eq!(result.provider_name, "Local");
    let merged = &result.models["gemini-flash-3.8"];
    assert_eq!(merged.tools, Some(false));
    assert_eq!(merged.output, Some(32000));
    assert_eq!(result.models["auto"].cost, None);
    assert_eq!(
        result.warnings,
        [
            "Gemini Flash 3.8: clamped output limit 65536 to 32000",
            "Auto: no catalog metadata, using API fields only",
        ]
    );
}

#[tokio::test]
async fn a_wrong_key_keeps_its_status() {
    let _lock = catalog_lock().await;
    let dir = temp_dir();
    write_cache(&dir, "models-dev.json", r#"{"openai":{"models":{"g":{}}}}"#);
    write_cache(&dir, "agent-one.json", r#"{"x":{}}"#);
    let base = serve(Arc::new(|_, _| status(401))).await;
    for protocol in [Some(Protocol::OpenaiChat), None] {
        let input = DiscoverInput {
            protocol,
            base_url: base.clone(),
            api_key: Some("test-key".to_owned()),
            ..Default::default()
        };
        let error = discover_provider(&dir, input).await.expect_err("refused");
        assert_eq!(ProviderError::of(&error).and_then(|e| e.status), Some(401));
    }
}

#[tokio::test]
async fn auto_discovery_counts_a_route_that_rejects_an_empty_body() {
    let _lock = catalog_lock().await;
    let dir = temp_dir();
    write_cache(&dir, "models-dev.json", r#"{"openai":{"models":{"g":{}}}}"#);
    write_cache(&dir, "agent-one.json", r#"{"x":{}}"#);
    let base = serve(Arc::new(|line, request| {
        let anthropic = request.contains("x-api-key");
        match line {
            "GET /v1/models?limit=1000" if anthropic => {
                ok(r#"{"data":[{"id":"claude-sonnet-5"}]}"#)
            }
            "GET /v1/models" => ok(r#"{"data":[{"id":"gpt-6-luna"}]}"#),
            "POST /v1/responses" | "POST /v1/messages" => status(400),
            _ => status(404),
        }
    }))
    .await;
    let input = DiscoverInput {
        base_url: format!("{base}/v1"),
        api_key: Some("test-key".to_owned()),
        ..Default::default()
    };
    let result = discover_provider(&dir, input).await.expect("discovery");
    assert_eq!(result.protocol, Protocol::AnthropicMessages);
    assert_eq!(
        result.models["gpt-6-luna"].protocol,
        Some(Protocol::OpenaiResponses)
    );
    assert_eq!(result.models["claude-sonnet-5"].protocol, None);
}

#[tokio::test]
async fn a_list_that_cannot_be_used_is_refused_with_the_reason() {
    let _lock = catalog_lock().await;
    let dir = temp_dir();
    write_cache(&dir, "models-dev.json", r#"{"openai":{"models":{"g":{}}}}"#);
    write_cache(&dir, "agent-one.json", r#"{"x":{}}"#);
    let twice = r#"{"data":[{"id":"same"},{"id":"SAME"}]}"#;
    let base = serve(Arc::new(move |_, _| ok(twice))).await;
    let input = DiscoverInput {
        protocol: Some(Protocol::OpenaiChat),
        base_url: format!("{base}/v1"),
        ..Default::default()
    };
    let found = discover_provider(&dir, input).await.expect("a list");
    assert_eq!(found.models.keys().collect::<Vec<_>>(), ["same"]);
    assert!(
        found
            .warnings
            .iter()
            .any(|w| w.contains("duplicate model id"))
    );

    for (answer, reason) in [
        (r#"{"data":"nope"}"#, "unexpected response schema"),
        (r#"{"data":[]}"#, "returned an empty list"),
    ] {
        let base = serve(Arc::new(move |_, _| ok(answer))).await;
        let input = DiscoverInput {
            protocol: Some(Protocol::OpenaiChat),
            base_url: format!("{base}/v1"),
            ..Default::default()
        };
        let error = discover_provider(&dir, input).await.expect_err("refused");
        assert!(error.message.contains(reason), "{answer}: {error}");
    }
}

/// What the provider says about its own model goes before the catalog, on every way of asking.
#[tokio::test]
async fn a_catalog_fills_only_what_the_provider_left_out() {
    let _lock = catalog_lock().await;
    let dir = temp_dir();
    let catalog = json!({"google": {"models": {"gemini-3.8-flash": {
        "canonical_model_id": "google/gemini-3.8-flash", "name": "Gemini 3.8 Flash",
        "limit": {"context": 1_048_576, "output": 65_536}, "tool_call": true, "reasoning": true,
        "cost": {"input": 1, "output": 4},
    }}}});
    write_cache(&dir, "models-dev.json", &catalog.to_string());
    write_cache(&dir, "agent-one.json", r#"{"x":{}}"#);
    let list = json!({"data": [
        {"id": "google/gemini-flash-3.8", "display_name": "Relay Flash", "context_length": 128_000,
            "supports_tools": false, "cost": {"input": 0.5, "output": 2}},
        {"id": "gemini-flash-3.8-preview", "context_length": 32_000},
    ]});
    let base = serve(Arc::new(move |line, _| match line {
        "GET /relay/v1/models" => ok(&list.to_string()),
        _ => status(404),
    }))
    .await;
    for protocol in [Some(Protocol::OpenaiChat), None] {
        let input = DiscoverInput {
            protocol,
            base_url: format!("{base}/relay/v1"),
            ..Default::default()
        };
        let found = discover_provider(&dir, input).await.expect("discovery");
        let models = serde_json::to_value(&found.models).expect("json");
        assert_eq!(
            models,
            json!({
                "google/gemini-flash-3.8": {
                    "name": "Relay Flash", "canonicalId": "google/gemini-3.8-flash", "context": 128_000,
                    "output": 65_536, "reasoning": true, "tools": false,
                    "cost": {"input": 0.5, "output": 2}, "source": "api",
                },
                "gemini-flash-3.8-preview": {
                    "name": "Gemini Flash 3.8 Preview", "context": 32_000, "source": "api",
                },
            })
        );
        let warning = "Gemini Flash 3.8 Preview: no catalog metadata, using API fields only";
        assert_eq!(found.warnings, [warning]);
    }
}

#[tokio::test]
async fn lm_studio_tells_more_about_its_models() {
    let _lock = catalog_lock().await;
    let dir = temp_dir();
    write_cache(&dir, "models-dev.json", r#"{"openai":{"models":{"g":{}}}}"#);
    write_cache(&dir, "agent-one.json", r#"{"x":{}}"#);
    let base = serve(Arc::new(|line, _| match line {
        "GET /v1/models" => ok(r#"{"data":[{"id":"qwen3-coder"}]}"#),
        "GET /api/v1/models" => ok(
            r#"{"models":[{"id":"qwen3-coder","max_context_length":65536,
            "capabilities":["tool_use","vision"]}]}"#,
        ),
        _ => status(404),
    }))
    .await;
    let input = DiscoverInput {
        protocol: Some(Protocol::OpenaiChat),
        base_url: format!("{base}/v1"),
        ..Default::default()
    };
    let found = discover_provider(&dir, input).await.expect("discovery");
    let model = &found.models["qwen3-coder"];
    assert_eq!(
        (model.context, model.tools, model.vision),
        (Some(65_536), Some(true), Some(true))
    );
    assert_eq!(model.source.as_deref(), Some("lmstudio"));
    assert!(
        found
            .warnings
            .iter()
            .any(|warning| warning.contains("lmstudio"))
    );
}

#[tokio::test]
async fn the_window_a_local_server_runs_wins_over_the_one_a_model_could_have() {
    let _lock = catalog_lock().await;
    let dir = temp_dir();
    write_cache(&dir, "models-dev.json", r#"{"openai":{"models":{"g":{}}}}"#);
    write_cache(&dir, "agent-one.json", r#"{"x":{}}"#);
    let base = serve(Arc::new(|line, _| match line {
        "GET /v1/models" => ok(r#"{"data":[{"id":"loaded"},{"id":"set"}]}"#),
        "GET /api/tags" => ok(r#"{"models":[{"name":"loaded"},{"name":"set"}]}"#),
        "GET /api/ps" => ok(r#"{"models":[{"name":"loaded","context_length":4096}]}"#),
        "POST /api/show" => ok(
            r#"{"parameters":"stop \"x\"\nnum_ctx                        8192",
            "model_info":{"llama.context_length":131072}}"#,
        ),
        _ => status(404),
    }))
    .await;
    let input = DiscoverInput {
        protocol: Some(Protocol::OpenaiChat),
        base_url: format!("{base}/v1"),
        ..Default::default()
    };
    let found = discover_provider(&dir, input).await.expect("discovery");
    assert_eq!(found.models["loaded"].context, Some(4096));
    assert_eq!(found.models["set"].context, Some(8192));
}

/// One address can speak three protocols, each with models of its own.
#[tokio::test]
async fn every_model_of_a_shared_address_goes_to_its_own_protocol() {
    let _lock = catalog_lock().await;
    let dir = temp_dir();
    write_cache(&dir, "models-dev.json", r#"{"openai":{"models":{"g":{}}}}"#);
    write_cache(&dir, "agent-one.json", r#"{"x":{}}"#);
    let base = serve(Arc::new(|line, request| match line {
        "GET /v1/models?limit=1000" if request.contains("x-api-key") => {
            ok(r#"{"data":[{"id":"claude-sonnet-5-5"}]}"#)
        }
        "GET /v1/models" => ok(r#"{"data":[{"id":"deepseek-v4-pro"},{"id":"gpt-6-luna"}]}"#),
        "GET /v1beta/models?pageSize=1000" => ok(r#"{"models":[{"name":"models/gemini-2.5-pro",
            "supportedGenerationMethods":["generateContent"]}]}"#),
        "POST /v1/chat/completions" | "POST /v1/messages" => status(400),
        _ => status(404),
    }))
    .await;
    let input = DiscoverInput {
        base_url: format!("curl {base}/v1/chat/completions"),
        api_key: Some("test-key".to_owned()),
        ..Default::default()
    };
    let found = discover_provider(&dir, input).await.expect("discovery");
    assert_eq!(found.protocol, Protocol::OpenaiChat);
    let own = |id: &str| found.models[id].protocol;
    assert_eq!([own("deepseek-v4-pro"), own("gpt-6-luna")], [None, None]);
    assert_eq!(own("claude-sonnet-5-5"), Some(Protocol::AnthropicMessages));
    assert_eq!(own("gemini-2.5-pro"), Some(Protocol::Gemini));
    assert_eq!(
        serde_json::to_value(&found.protocol_base_urls).expect("json"),
        json!({"openai-chat": format!("{base}/v1"), "anthropic-messages": format!("{base}/v1"),
            "gemini": format!("{base}/v1beta")})
    );
}
