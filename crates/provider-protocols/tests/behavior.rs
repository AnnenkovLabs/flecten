//! Requests that the recordings do not show: attachments, refused thinking, headers of one
//! provider, and models that only look like others.

use std::sync::Arc;

use fl_base::Abort;
use fl_base::error::codes;
use fl_provider_protocols::{EffortEndpoint, keeps_cache_on_effort_change};
use fl_provider_wire::{FailureKind, failure_kind};
use futures_util::StreamExt;
use serde_json::{Value, json};

use crate::support::{Answer, Outcome, Script, Setup, adapter, request, run, setup, silent, sse};

const HOST: &str = "https://x.example/v1";

async fn send(setup: &Setup, fetch: &Arc<Script>, fields: Value) -> Outcome {
    run(&*adapter(setup, fetch.clone(), silent()), request(fields)).await
}

/// The body that a request gives.
async fn body_of(setup: &Setup, fields: Value) -> Value {
    let fetch = Script::new([Answer::error(400, "no")]);
    send(setup, &fetch, fields).await;
    fetch.bodies().remove(0)
}

/// A header of the first request.
async fn header_of(setup: &Setup, name: &str) -> String {
    let fetch = Script::new([Answer::error(400, "no")]);
    send(setup, &fetch, json!({})).await;
    let requests = fetch.requests();
    let value = requests[0].headers.get(name);
    value.map_or_else(String::new, |value| {
        value.to_str().expect("text").to_owned()
    })
}

#[tokio::test]
async fn attachments_that_a_protocol_cannot_take_stop_the_request() {
    let cases = [
        (
            "openai-chat",
            "audio/ogg",
            "a.ogg",
            "Chat audio input accepts WAV or MP3. Convert a.ogg before attaching it.",
        ),
        (
            "openai-responses",
            "audio/wav",
            "a.wav",
            "This Responses connection does not accept audio input. Select a Chat Completions or Gemini audio model.",
        ),
        (
            "anthropic-messages",
            "audio/wav",
            "a.wav",
            "Anthropic does not accept audio input. Select an audio model before attaching audio.",
        ),
        (
            "anthropic-messages",
            "image/avif",
            "a.avif",
            "Anthropic does not accept AVIF images (a.avif). Convert it to PNG, JPEG, WebP, or GIF before attaching.",
        ),
    ];
    for (protocol, media_type, name, message) in cases {
        let fetch = Script::new([]);
        let image = json!({ "mediaType": media_type, "data": "AAAA", "name": name });
        let messages = json!([{ "role": "user", "content": "hi", "images": [image] }]);
        let fields = json!({ "messages": messages });
        let outcome = send(&setup(protocol, HOST), &fetch, fields).await;
        assert_eq!(outcome.error.as_deref(), Some(message));
        assert!(fetch.requests().is_empty());
    }
}

/// An invalid request is final, and this one is wrong only for the model that was asked.
#[tokio::test]
async fn a_refused_attachment_can_go_to_a_fallback_model() {
    let image = json!({ "mediaType": "audio/wav", "data": "AAAA", "name": "a.wav" });
    let messages = json!([{ "role": "user", "content": "hi", "images": [image] }]);
    let setup = setup("anthropic-messages", HOST);
    let provider = adapter(&setup, Script::new([]), silent());
    let request = request(json!({ "messages": messages }));
    let mut answer = provider.stream(request, Abort::new(), None);
    let error = answer.next().await.expect("an end").expect_err("a refusal");
    assert_eq!(error.code, codes::PROVIDER_FAILED);
    assert_eq!(failure_kind(&error), FailureKind::Unknown);
}

#[tokio::test]
async fn refused_thinking_is_left_out_once_and_for_all() {
    let setup = setup("anthropic-messages", "https://api.anthropic.com");
    let refusal = r#"{"error":{"type":"invalid_request_error","message":"The block is bound to a different conversation"}}"#;
    let end = sse(&[
        json!({ "type": "message_delta", "delta": { "stop_reason": "end_turn" } }),
        json!({ "type": "message_stop" }),
    ]);
    let fields = json!({ "messages": [
        { "role": "user", "content": "hi" },
        {
            "role": "assistant", "content": "Hello", "reasoning": "deep", "toolCalls": [],
            "providerData": { "kind": "anthropic", "blocks": [
                { "type": "thinking", "thinking": "deep", "signature": "refused-in-this-test" },
                { "type": "text", "text": "Hello" },
            ] },
        },
        { "role": "user", "content": "more" },
    ] });
    let has_thinking = |body: &Value| body.to_string().contains("refused-in-this-test");

    let fetch = Script::new([Answer::error(400, refusal), Answer::sse(&end)]);
    let outcome = send(&setup, &fetch, fields.clone()).await;
    assert_eq!(outcome.error, None);
    let bodies = fetch.bodies();
    assert_eq!(
        bodies.iter().map(has_thinking).collect::<Vec<_>>(),
        [true, false]
    );
    assert_eq!(bodies[1]["messages"][1]["content"][0]["text"], "Hello");

    // The next request knows, and another refusal is an error and not a loop.
    let fetch = Script::new([Answer::error(400, refusal)]);
    let outcome = send(&setup, &fetch, fields).await;
    assert!(outcome.error.is_some());
    assert!(!has_thinking(&fetch.bodies()[0]));
}

#[tokio::test]
async fn open_code_gets_a_session_and_a_client() {
    let mut setup = setup("openai-chat", "https://opencode.ai/zen/v1");
    let session = header_of(&setup, "x-opencode-session").await;
    assert!(
        session.starts_with("flecten:") && session.len() == 44,
        "{session}"
    );
    assert!(
        header_of(&setup, "user-agent")
            .await
            .starts_with("flecten/")
    );
    setup.config["promptCacheKey"] = "chat-1".into();
    setup.config["headers"] = json!({ "User-Agent": "mine" });
    assert_eq!(header_of(&setup, "x-opencode-session").await, "chat-1");
    assert_eq!(header_of(&setup, "user-agent").await, "mine");
    setup.config["headers"] = json!({ "X-OpenCode-Session": "mine" });
    assert_eq!(header_of(&setup, "x-opencode-session").await, "mine");

    for (id, url, known) in [
        ("opencode", "https://example.com/v1", true),
        ("opencode-go", "https://example.com/v1", true),
        ("own", "https://api.opencode.ai/v1", true),
        ("openai", "https://api.openai.com/v1", false),
        ("own", "https://notopencode.ai/v1", false),
    ] {
        let mut setup = crate::support::setup("openai-chat", url);
        setup.id = id.into();
        let session = header_of(&setup, "x-opencode-session").await;
        assert_eq!(!session.is_empty(), known, "{id} {url}");
    }
}

#[tokio::test]
async fn a_beta_from_the_settings_stays_whatever_its_case() {
    let mut setup = setup("anthropic-messages", HOST);
    setup.config["headers"] = json!({ "Anthropic-Beta": "mine-1" });
    setup.config["promptCacheTtl"] = "1h".into();
    let beta = header_of(&setup, "anthropic-beta").await;
    assert_eq!(beta, "mine-1,extended-cache-ttl-2025-04-11");
}

#[tokio::test]
async fn a_parameter_may_have_the_name_of_a_keyword() {
    let parameters = json!({
        "type": "object",
        "properties": {
            "format": { "type": "string", "format": "uri" },
            "definitions": { "type": "string" },
        },
        "required": ["format"],
    });
    let tool = json!({ "name": "save", "description": "Save", "parameters": parameters });
    let body = body_of(&setup("openai-chat", HOST), json!({ "tools": [tool] })).await;
    let sent = &body["tools"][0]["function"]["parameters"];
    let expected = json!({ "format": { "type": "string" }, "definitions": { "type": "string" } });
    assert_eq!(sent["properties"], expected);
}

#[tokio::test]
async fn deferred_tools_go_only_to_claude_models_that_load_them() {
    let tool = |name: &str, deferred: bool| {
        json!({
            "name": name,
            "description": "",
            "parameters": { "type": "object" },
            "deferLoading": deferred,
        })
    };
    let late = tool("late", true);
    for (model, takes_them) in [
        ("claude-sonnet-4-5-20250929", true),
        ("claude-3-5-sonnet-20241022", false),
        ("claude-3-7-sonnet-20250219", false),
    ] {
        let fields = json!({
            "apiModel": model,
            "tools": [tool("read", false)],
            "deferredTools": [late],
        });
        let setup = setup("anthropic-messages", "https://api.anthropic.com");
        let body = body_of(&setup, fields).await;
        let names: Vec<&Value> = body["tools"]
            .as_array()
            .expect("tools")
            .iter()
            .map(|tool| &tool["name"])
            .collect();
        assert_eq!(
            names.contains(&&json!("late")),
            takes_them,
            "{model}: {names:?}"
        );
        if takes_them {
            let late = body["tools"].as_array().and_then(|tools| tools.last());
            assert_eq!(late.map(|tool| &tool["defer_loading"]), Some(&json!(true)));
        }
    }
}

#[tokio::test]
async fn the_size_of_a_qwen_model_is_not_its_version() {
    let setup = setup("openai-chat", "https://dashscope-intl.aliyuncs.com/v1");
    let fields = |model: &str| json!({ "apiModel": model, "reasoning": "low" });
    let body = body_of(&setup, fields("qwen3-235b-a22b")).await;
    assert!(body["thinking_budget"].is_u64(), "{body}");
    assert_eq!(body.get("reasoning_effort"), None);
    let body = body_of(&setup, fields("qwen3.8-max")).await;
    assert!(body["reasoning_effort"].is_string(), "{body}");
}

#[test]
fn a_level_change_keeps_the_cache_only_where_the_api_takes_it_in_a_message() {
    let config = serde_json::from_value(setup("openai-chat", HOST).config);
    let config: fl_config::ProviderConfig = config.expect("a config");
    let keeps = |protocol, base_url, model_id| {
        keeps_cache_on_effort_change(&EffortEndpoint {
            protocol,
            base_url,
            model_id,
            model: None,
            thinking: config.thinking,
        })
    };
    let anthropic = "https://api.anthropic.com";
    use fl_config::Protocol::{AnthropicMessages, OpenaiChat};
    assert!(keeps(AnthropicMessages, anthropic, "claude-opus-5-5"));
    assert!(!keeps(AnthropicMessages, anthropic, "claude-sonnet-4-5"));
    assert!(!keeps(OpenaiChat, "https://api.openai.com/v1", "gpt-6.1"));
}
