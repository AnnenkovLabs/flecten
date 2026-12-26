//! Calls that a model or its host cannot be forced to make.

use fl_provider_protocols::Warn;
use serde_json::{Value, json};

use crate::support::{Answer, Script, Setup, adapter, run};

/// The body for a call that the harness needs, from a model with these settings.
async fn asked(config: Value, model: &str, reasoning: Option<&str>) -> Value {
    let fetch = Script::new([Answer::error(400, "no")]);
    let warn: Warn = std::sync::Arc::new(|_: &str| {});
    let provider = adapter(&Setup::new(config), fetch.clone(), warn);
    let mut request = json!({
        "model": model, "system": "Review", "messages": [{ "role": "user", "content": "Review." }],
        "tools": [{ "name": "verdict", "description": "Verdict", "parameters": { "type": "object", "properties": {} } }],
        "toolChoice": "required", "maxTokens": 512, "unforcedMaxTokens": 2048,
    });
    if let Some(reasoning) = reasoning {
        request["reasoning"] = json!(reasoning);
    }
    let request = serde_json::from_value(request).expect("a request");
    run(&*provider, request).await;
    fetch.bodies().remove(0)
}

fn claude(model: &str) -> Value {
    json!({
        "protocol": "anthropic-messages", "baseUrl": "http://127.0.0.1:1",
        "models": { model: { "tools": true } },
    })
}

#[tokio::test]
async fn claude_models_that_refuse_a_forced_call_are_asked_with_a_strict_tool() {
    for model in [
        "claude-opus-5-5",
        "claude-opus-5-6",
        "claude-sonnet-5-6",
        "claude-fable-5-2",
        "claude-sonnet-5-5",
    ] {
        for reasoning in ["none", "high"] {
            let body = asked(claude(model), model, Some(reasoning)).await;
            assert_eq!(body["tool_choice"], json!({ "type": "auto" }), "{model}");
            assert_eq!(body["tools"][0]["strict"], true, "{model}");
            let switched_off = body["thinking"]["type"] == "disabled";
            assert!(!switched_off, "{model} answers 400 to it");
        }
        let body = asked(claude(model), model, Some("none")).await;
        assert_eq!(body["max_tokens"], 2048, "{model}");
    }
    let model = "claude-opus-5";
    let body = asked(claude(model), model, Some("none")).await;
    assert_eq!(body["tool_choice"], json!({ "type": "any" }));
    assert_eq!(body["max_tokens"], 512);
    assert_eq!(body["thinking"], json!({ "type": "disabled" }));
    assert_eq!(body["tools"][0].get("strict"), None);
}

#[tokio::test]
async fn a_host_that_forces_only_without_thinking_is_forced_when_it_is_off() {
    let config = json!({
        "protocol": "openai-chat", "baseUrl": "http://127.0.0.1:1", "thinkingParam": "thinking",
        "forcedToolChoice": "thinking_off", "models": { "reasoner": { "tools": true } },
    });
    let off = asked(config.clone(), "reasoner", Some("none")).await;
    assert_eq!(off["tool_choice"], "required");
    assert_eq!(off["thinking"], json!({ "type": "disabled" }));
    assert_eq!(off["max_tokens"], 512);
    for reasoning in [None, Some("high")] {
        let body = asked(config.clone(), "reasoner", reasoning).await;
        assert_eq!(body["tool_choice"], "auto", "{reasoning:?}");
        assert_eq!(body["max_tokens"], 2048);
    }
}
