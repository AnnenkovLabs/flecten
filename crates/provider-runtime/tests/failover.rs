//! A provider behind its fallbacks, and what its limits stop.

use std::sync::Arc;

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use fl_base::error::LimitKind;
use fl_config::HarnessConfig;
use fl_events::provider::{ModelEvent, ResponseStatus};
use fl_provider_runtime::invalidate_provider_authorization;
use fl_provider_wire::ProviderError;
use serde_json::{Value, json};

use crate::registry::registry;
use crate::support::{Log, chat_answer, collect, config, request, serve, text};

fn refusal(status: u16, body: Value) -> Response {
    let status = StatusCode::from_u16(status).unwrap();
    (status, [("retry-after", "0")], Json(body)).into_response()
}

fn models(log: &Log) -> Vec<String> {
    let log = log.lock().unwrap();
    log.iter()
        .map(|seen| seen.json()["model"].as_str().unwrap().to_owned())
        .collect()
}

/// `primary` that answers with `respond` and `backup` that calls a tool.
async fn pair(
    name: &str,
    respond: Arc<dyn Fn() -> Response + Send + Sync>,
) -> (HarnessConfig, Log, Log) {
    let (first, asked) = serve(Arc::new(move |_| respond())).await;
    let call = json!({"index": 0, "id": "call-1", "function": {"name": "read", "arguments": "{\"path\":\"a.ts\"}"}});
    let calls =
        json!({"choices": [{"delta": {"tool_calls": [call]}, "finish_reason": "tool_calls"}]});
    let answer = format!("data: {calls}\n\ndata: [DONE]\n\n");
    let (second, helped) = serve(Arc::new(move |_| answer.clone().into_response())).await;
    let provider = |url| json!({"protocol": "openai-chat", "baseUrl": url, "transport": {"retries": 0}, "models": {}});
    let backup = format!("{name}-backup");
    let providers = json!({name: provider(first), backup.clone(): provider(second)});
    let mut config = config(name, "p-model", providers);
    config.failover = serde_json::from_value(json!({
        "enabled": true, "retryBudget": 0, "failureThreshold": 1,
        "providers": [{"provider": backup, "model": "b-model"}],
    }))
    .unwrap();
    (config, asked, helped)
}

#[tokio::test]
async fn another_provider_takes_over_the_whole_request_and_says_why() {
    let limited = Arc::new(|| refusal(429, json!({"error": {"message": "rate limited"}})));
    let (config, asked, helped) = pair("switch", limited).await;
    let active = registry().create_provider(&config, None).unwrap();
    let mut ask = request("p-model");
    ask.reasoning = serde_json::from_value(json!("high")).unwrap();
    let read =
        json!({"name": "read", "description": "Read a file", "parameters": {"type": "object"}});
    ask.tools = vec![serde_json::from_value(read).unwrap()].into();
    let events = collect(&active.provider, ask.clone()).await.unwrap();
    let ModelEvent::Response { response } = &events[0] else {
        panic!("the failed attempt comes first: {events:?}");
    };
    assert_eq!(response.status, ResponseStatus::Failed);
    let route = (response.provider.as_deref(), response.model.as_deref());
    assert_eq!(route, (Some("switch"), Some("p-model")));
    let place = |wanted: fn(&ModelEvent) -> bool| events.iter().position(wanted).unwrap();
    let route = place(|event| matches!(event, ModelEvent::Route { .. }));
    let ModelEvent::Route {
        provider,
        model,
        reason,
    } = &events[route]
    else {
        unreachable!()
    };
    assert_eq!(
        [provider, model, reason],
        ["switch-backup", "b-model", "rate_limit"]
    );
    assert!(route < place(|event| matches!(event, ModelEvent::ToolCall { .. })));
    let sent = helped.lock().unwrap()[0].json();
    assert_eq!(sent["model"], "b-model");
    assert_eq!(sent["reasoning_effort"], "high");
    assert_eq!(sent["tools"].as_array().unwrap().len(), 1);

    // The first provider failed as often as it may, so the next request goes past it.
    collect(&active.provider, ask).await.unwrap();
    assert_eq!((models(&asked).len(), models(&helped).len()), (1, 2));
    let last = active.provider.last_used().unwrap();
    assert_eq!(last, ("switch-backup".to_owned(), "b-model".to_owned()));
}

#[tokio::test]
async fn a_refused_key_or_a_long_prompt_is_not_sent_elsewhere() {
    let long = json!({"error": {"code": "context_length_exceeded", "message": "too long"}});
    let key = json!({"error": {"message": "bad key"}});
    for (name, status, body, kind) in [
        ("no-key", 401, key, "auth"),
        ("too-long", 400, long, "context"),
    ] {
        let respond = Arc::new(move || refusal(status, body.clone()));
        let (config, _, helped) = pair(name, respond).await;
        let active = registry().create_provider(&config, None).unwrap();
        let error = collect(&active.provider, request("p-model")).await;
        let error = error.unwrap_err();
        assert_eq!(fl_provider_wire::failure_kind(&error).as_str(), kind);
        assert!(models(&helped).is_empty());
    }
}

#[tokio::test]
async fn a_model_can_name_its_own_fallback() {
    let (url, log) = serve(Arc::new(|seen| {
        if seen.json()["model"] == "first" {
            refusal(429, json!({"error": {"message": "rate limited"}}))
        } else {
            chat_answer()
        }
    }))
    .await;
    let providers = json!({"own": {"protocol": "openai-chat", "baseUrl": url,
        "transport": {"retries": 0},
        "models": {"first": {"failoverModels": ["second"]}, "second": {}}}});
    let mut config = config("own", "first", providers);
    config.failover.enabled = true;
    config.failover.retry_budget = Some(0);
    let active = registry().create_provider(&config, None).unwrap();
    let events = collect(&active.provider, request("first")).await.unwrap();
    assert_eq!(text(&events), "OK");
    assert_eq!(models(&log), ["first", "second"]);
}

/// Every chat makes its own provider, and a limit holds for all of them.
#[tokio::test]
async fn a_used_up_model_is_not_asked_again_and_leaves_the_others_usable() {
    let (url, log) = serve(Arc::new(|seen| {
        if seen.json()["model"] == "frontier" {
            let error = json!({"code": "model_quota_exhausted", "type": "rate_limit_error"});
            (StatusCode::TOO_MANY_REQUESTS, Json(json!({"error": error}))).into_response()
        } else {
            chat_answer()
        }
    }))
    .await;
    let config = config(
        "quota",
        "frontier",
        json!({"quota": {"protocol": "openai-chat", "baseUrl": url, "transport": {"retries": 2},
        "models": {
            "frontier": {"quotaGroup": "premium"}, "alias": {"quotaGroup": "premium"},
            "available": {"quotaGroup": "standard"},
        }}}),
    );
    let ask = |model: &'static str| {
        let active = registry().create_provider(&config, None).unwrap();
        async move { collect(&active.provider, request(model)).await }
    };
    for model in ["frontier", "frontier", "alias"] {
        let error = ask(model).await.unwrap_err();
        let detail = ProviderError::of(&error).unwrap();
        assert_eq!(detail.limit_kind, Some(LimitKind::ModelQuota));
        assert_eq!(
            detail.provider_code.as_deref(),
            Some("model_quota_exhausted")
        );
        // What was not sent has no time at which another try would help.
        assert!(detail.requested || !error.retry().allowed);
        assert_eq!(error.retry().after, None);
    }
    assert_eq!(text(&ask("available").await.unwrap()), "OK");
    assert_eq!(models(&log), ["frontier", "available"]);
    invalidate_provider_authorization("quota");
    ask("frontier").await.unwrap_err();
    assert_eq!(models(&log), ["frontier", "available", "frontier"]);
}

#[tokio::test]
async fn the_reset_of_a_subscription_comes_from_the_headers_and_nobody_waits_for_it() {
    let reset = fl_base::time::now_ms() / 1000 + 3600;
    let (url, log) = serve(Arc::new(move |_| {
        let headers = [
            ("anthropic-ratelimit-unified-status", "rejected".to_owned()),
            (
                "anthropic-ratelimit-unified-representative-claim",
                "five_hour".to_owned(),
            ),
            ("anthropic-ratelimit-unified-reset", reset.to_string()),
        ];
        let body = Json(json!({"error": {"type": "usage_limit_reached"}}));
        (StatusCode::TOO_MANY_REQUESTS, headers, body).into_response()
    }))
    .await;
    let providers = json!({"window": {"protocol": "openai-chat", "baseUrl": url,
        "transport": {"retries": 2}, "models": {"m": {}}}});
    let active = registry()
        .create_provider(&config("window", "m", providers), None)
        .unwrap();
    assert_eq!(active.provider.last_used(), None);
    let error = collect(&active.provider, request("m")).await.unwrap_err();
    let detail = ProviderError::of(&error).unwrap();
    assert_eq!(detail.limit_kind, Some(LimitKind::FiveHour));
    assert_eq!(detail.reset_at, Some(reset * 1000));
    assert_eq!(detail.provider_code.as_deref(), Some("usage_limit_reached"));
    assert_eq!((error.status(), models(&log).len()), (Some(429), 1));
}
