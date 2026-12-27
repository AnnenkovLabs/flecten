use std::sync::Arc;

use axum::http::StatusCode;
use axum::response::IntoResponse;
use fl_provider_runtime::{ProviderRegistry, invalidate_provider_authorization, list_providers};
use serde_json::json;

use crate::support::{chat_answer, collect, config, request, serve, text};

pub fn registry() -> ProviderRegistry {
    ProviderRegistry::new(Arc::new(|_| unreachable!("no test protects a provider")))
}

#[tokio::test]
async fn the_model_and_variant_shape_the_request() {
    let (url, log) = serve(Arc::new(|_| chat_answer())).await;
    let config = config(
        "shape",
        "m",
        json!({"shape": {"protocol": "openai-chat", "baseUrl": url, "apiKey": "k", "models": {
            "m": {"apiId": "vendor/real", "tools": false, "variants": {"short": {"maxOutputTokens": 64}}},
        }}}),
    );
    let active = registry().create_provider(&config, None).unwrap();
    let mut ask = request("m");
    ask.variant = Some("short".to_owned());
    let events = collect(&active.provider, ask).await.unwrap();
    assert_eq!(text(&events), "OK");
    let sent = log.lock().unwrap()[0].json();
    assert_eq!(sent["model"], "vendor/real");
    assert_eq!(
        sent["max_tokens"]
            .as_u64()
            .or(sent["max_completion_tokens"].as_u64()),
        Some(64)
    );
    assert_eq!(list_providers(&config)[0].protocol, "openai-chat");
}

#[tokio::test]
async fn the_extras_of_a_model_and_its_variant_reach_the_provider() {
    let (url, log) = serve(Arc::new(|_| chat_answer())).await;
    let config = config(
        "extras",
        "m",
        json!({"extras": {"protocol": "openai-chat", "baseUrl": url, "apiKey": "k", "models": {
            "m": {
                "headers": {"x-model": "yes"}, "extraBody": {"service_tier": "priority"},
                "compat": {"reasoningReplay": "never", "streamUsage": false},
                "variants": {"fast": {"body": {"service_tier": "flex"}, "headers": {"x-variant": "yes"},
                    "temperature": 0.2, "reasoning": "low", "maxOutputTokens": 200}},
            },
        }}}),
    );
    let active = registry().create_provider(&config, None).unwrap();
    let mut ask = request("m");
    ask.reasoning = Some(fl_proto::reasoning_effort::ReasoningEffort::High);
    let earlier = json!([{"role": "user", "content": "check"},
        {"role": "assistant", "content": "done", "reasoning": "hidden", "toolCalls": []}]);
    ask.messages = serde_json::from_value::<Vec<fl_events::Message>>(earlier)
        .unwrap()
        .into();
    collect(&active.provider, ask.clone()).await.unwrap();
    ask.variant = Some("fast".to_owned());
    ask.max_tokens = 100;
    collect(&active.provider, ask).await.unwrap();
    let log = log.lock().unwrap();
    let (plain, fast) = (log[0].json(), log[1].json());
    assert_eq!(
        (&plain["service_tier"], &fast["service_tier"]),
        (&json!("priority"), &json!("flex"))
    );
    assert_eq!(
        (log[0].header("x-model"), log[1].header("x-model")),
        ("yes", "yes")
    );
    assert_eq!(
        (log[0].header("x-variant"), log[1].header("x-variant")),
        ("", "yes")
    );
    assert_eq!(
        (&fast["temperature"], &fast["reasoning_effort"]),
        (&json!(0.2), &json!("low"))
    );
    // The person asked for less than the variant allows.
    assert_eq!(fast["max_tokens"], 100);
    assert!(!plain.to_string().contains("hidden") && plain.get("stream_options").is_none());
}

#[test]
fn a_provider_without_its_key_is_not_made() {
    let config = config(
        "keyless",
        "m",
        json!({"keyless": {"protocol": "openai-chat", "baseUrl": "http://127.0.0.1:1",
            "apiKeyEnv": "FLECTEN_TEST_NO_SUCH_KEY", "models": {"m": {}}}}),
    );
    let error = registry().create_provider(&config, None).err().unwrap();
    assert!(error.message.contains("FLECTEN_TEST_NO_SUCH_KEY"));
}

#[cfg(unix)]
#[tokio::test]
async fn a_command_token_stays_until_reauthorized() {
    let folder = fl_base::testing::temp_dir();
    let token = folder.join("token");
    std::fs::write(&token, "first\n").unwrap();
    let (url, log) = serve(Arc::new(|_| chat_answer())).await;
    let config = config(
        "command",
        "m",
        json!({"command": {"protocol": "openai-chat", "baseUrl": url, "models": {"m": {}},
            "auth": {"command": "cat", "args": [token]}}}),
    );
    let active = registry().create_provider(&config, None).unwrap();
    collect(&active.provider, request("m")).await.unwrap();
    std::fs::write(&token, "second\n").unwrap();
    collect(&active.provider, request("m")).await.unwrap();
    invalidate_provider_authorization("command");
    collect(&active.provider, request("m")).await.unwrap();
    let sent: Vec<String> = log
        .lock()
        .unwrap()
        .iter()
        .map(|seen| seen.header("authorization").to_owned())
        .collect();
    assert_eq!(sent, ["Bearer first", "Bearer first", "Bearer second"]);
}

#[cfg(unix)]
#[tokio::test]
async fn a_refused_command_token_is_asked_for_again() {
    let folder = fl_base::testing::temp_dir();
    let token = folder.join("token");
    std::fs::write(&token, "stale\n").unwrap();
    let (url, log) = serve(Arc::new(|seen| match seen.header("authorization") {
        "Bearer fresh" => chat_answer(),
        _ => (StatusCode::UNAUTHORIZED, "expired").into_response(),
    }))
    .await;
    let config = config(
        "refused",
        "m",
        json!({"refused": {"protocol": "openai-chat", "baseUrl": url, "models": {"m": {}},
            "auth": {"command": "cat", "args": [token]}}}),
    );
    let active = registry().create_provider(&config, None).unwrap();
    assert!(collect(&active.provider, request("m")).await.is_err());
    std::fs::write(&token, "fresh\n").unwrap();
    collect(&active.provider, request("m")).await.unwrap();
    assert_eq!(log.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn a_failing_model_gives_way_to_the_fallback() {
    let (url, _) = serve(Arc::new(|seen| {
        if seen.json()["model"] == "bad" {
            (StatusCode::INTERNAL_SERVER_ERROR, "boom").into_response()
        } else {
            chat_answer()
        }
    }))
    .await;
    let mut config = config(
        "fallback",
        "bad",
        json!({"fallback": {"protocol": "openai-chat", "baseUrl": url, "apiKey": "k",
            "transport": {"retries": 0}, "failoverModels": ["good"],
            "models": {"bad": {}, "good": {}}}}),
    );
    config.failover.enabled = true;
    let active = registry().create_provider(&config, None).unwrap();
    let events = collect(&active.provider, request("bad")).await.unwrap();
    assert_eq!(text(&events), "OK");
    let last = active.provider.last_used().unwrap();
    assert_eq!(last, ("fallback".to_owned(), "good".to_owned()));
}

#[tokio::test]
async fn checks_report_what_answered_and_what_failed() {
    let (url, _) = serve(Arc::new(|seen| {
        if seen.json()["model"] == "gone" {
            (StatusCode::UNAUTHORIZED, "no").into_response()
        } else {
            chat_answer()
        }
    }))
    .await;
    let config = config(
        "checked",
        "m",
        json!({"checked": {"protocol": "openai-chat", "baseUrl": url, "apiKey": "k",
            "models": {"m": {}, "gone": {}}}}),
    );
    let definition = &config.providers["checked"];
    let good = registry().test_provider(definition, "m", "test").await;
    assert_eq!((good.ok, good.message.as_str()), (true, "OK"));
    let bad = registry().test_provider(definition, "gone", "test").await;
    assert_eq!((bad.ok, bad.status), (false, Some(401)));
    let probe = registry().probe_model("checked", definition, "m").await;
    assert!(probe.text && !probe.tools);
    assert_eq!(probe.reasoning, None);
}

#[tokio::test]
async fn the_limit_of_a_variant_holds_for_a_call_that_cannot_be_forced() {
    let (url, log) = serve(Arc::new(|_| chat_answer())).await;
    let model = "claude-opus-5-5";
    let config = config(
        "capped",
        model,
        json!({"capped": {"protocol": "anthropic-messages", "baseUrl": url, "apiKey": "k", "models": {
            model: {"tools": true, "variants": {"short": {"maxOutputTokens": 600}}},
        }}}),
    );
    let active = registry().create_provider(&config, None).unwrap();
    let mut ask = request(model);
    ask.variant = Some("short".to_owned());
    ask.tools = vec![
        serde_json::from_value(json!({
            "name": "verdict", "description": "Verdict", "parameters": {"type": "object"},
        }))
        .unwrap(),
    ]
    .into();
    ask.tool_choice = Some(fl_events::provider::ToolChoice::Required);
    (ask.max_tokens, ask.unforced_max_tokens) = (512, Some(2048));
    let _ = collect(&active.provider, ask).await;
    assert_eq!(log.lock().unwrap()[0].json()["max_tokens"], 600);
}

/// Signs of life without a word of the answer do not hold a run for ever.
#[tokio::test]
async fn the_common_patience_counts_for_a_provider_that_only_pings() {
    use fl_provider_wire::{FailureKind, failure_kind};
    let pings = Arc::new(|_: &crate::support::Seen| {
        let pings = futures_util::stream::unfold((), |()| async {
            tokio::time::sleep(std::time::Duration::from_millis(15)).await;
            Some((Ok::<_, std::io::Error>(": keepalive\n\n"), ()))
        });
        let kind = [("content-type", "text/event-stream")];
        (kind, axum::body::Body::from_stream(pings)).into_response()
    });
    let (url, _) = serve(pings).await;
    let mut config = config(
        "pinging",
        "m",
        json!({"pinging": {"protocol": "anthropic-messages", "baseUrl": url, "apiKey": "k", "models": {"m": {}}}}),
    );
    config.transport =
        serde_json::from_value(json!({"timeoutMs": 5000, "idleTimeoutMs": 70, "retries": 0}))
            .unwrap();
    let active = registry().create_provider(&config, None).unwrap();
    let error = collect(&active.provider, request("m")).await.unwrap_err();
    assert_eq!(failure_kind(&error), FailureKind::Timeout);
    assert!(error.retry().allowed);
}

/// One provider can serve families of models over protocols of their own.
#[tokio::test]
async fn every_model_goes_to_the_address_of_its_protocol() {
    let (url, log) = serve(Arc::new(|_| StatusCode::BAD_REQUEST.into_response())).await;
    let config = config(
        "unified",
        "deepseek-v4-pro",
        json!({"unified": {
            "protocol": "openai-chat", "baseUrl": format!("{url}/v1"), "apiKey": "k",
            "protocolBaseUrls": {"anthropic-messages": format!("{url}/v1"), "gemini": format!("{url}/v1beta")},
            "models": {
                "deepseek-v4-pro": {}, "claude-sonnet-5-5": {"protocol": "anthropic-messages"},
                "gemini-2.5-pro": {"protocol": "gemini"},
            },
        }}),
    );
    let active = registry().create_provider(&config, None).unwrap();
    for model in ["deepseek-v4-pro", "claude-sonnet-5-5", "gemini-2.5-pro"] {
        collect(&active.provider, request(model)).await.unwrap_err();
    }
    let log = log.lock().unwrap();
    let paths: Vec<&str> = log.iter().map(|seen| seen.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "/v1/chat/completions",
            "/v1/messages",
            "/v1beta/models/gemini-2.5-pro:streamGenerateContent",
        ]
    );
}

#[tokio::test]
async fn a_password_the_browser_used_leaves_in_no_request() {
    let (url, log) = serve(Arc::new(|_| chat_answer())).await;
    let config = config(
        "hidden",
        "m",
        json!({"hidden": {"protocol": "openai-chat", "baseUrl": url, "apiKey": "k", "models": {"m": {}}}}),
    );
    fl_base::redact::hide_from_models(
        vec!["typed-0-word".to_owned()],
        "[[password:a.test]]",
        false,
    );
    let mut ask = request("m");
    ask.system = "The page shows typed-0-word.".to_owned();
    let messages = json!([{"role": "user", "content": "is it typed-0-word?"},
        {"role": "assistant", "content": "", "reasoning": "", "toolCalls":
            [{"id": "typed-0-word", "name": "bash", "args": {"command": ["echo typed-0-word"]}}]},
        {"role": "tool", "toolCallId": "typed-0-word", "name": "bash", "content": "typed-0-word"}]);
    ask.messages = serde_json::from_value::<Vec<fl_events::Message>>(messages)
        .unwrap()
        .into();
    let active = registry().create_provider(&config, None).unwrap();
    collect(&active.provider, ask).await.unwrap();
    let mut sent = log.lock().unwrap()[0].json();
    // An id is no text, and a changed one would break the request.
    let calls = sent["messages"][2]["tool_calls"].take();
    assert_eq!(calls[0]["id"], "typed-0-word");
    assert!(
        calls[0]["function"]["arguments"]
            .as_str()
            .unwrap()
            .contains("echo [[password:a.test]]")
    );
    sent["messages"][3]["tool_call_id"].take();
    assert!(!sent.to_string().contains("typed-0-word"), "{sent}");
    assert_eq!(sent.to_string().matches("[[password:a.test]]").count(), 3);
}
