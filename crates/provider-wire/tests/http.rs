use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::error::{Error, LimitKind, codes};
use fl_base::{Abort, Result};
use fl_provider_wire::{
    FailureKind, HttpResponse, Origin, PostOptions, QuotaScope, TransportReason, endpoint,
    failure_kind, normalize_base_url, post_stream,
};
use serde_json::json;
use tokio::time::{Instant, sleep};

use crate::support::{Script, answer, detail, headers};

const JSON: (&str, &str) = ("content-type", "application/json");

fn options(script: &Arc<Script>) -> PostOptions {
    PostOptions::new(
        "https://provider.example/v1/chat",
        json!({ "b": 1, "a": 2 }),
        script.clone(),
    )
}

fn scoped(script: &Arc<Script>, provider: &str) -> PostOptions {
    let scope = QuotaScope {
        provider_id: provider.into(),
        ..Default::default()
    };
    PostOptions {
        scope: Some(scope),
        ..options(script)
    }
}

async fn post(options: PostOptions) -> Result<HttpResponse> {
    post_stream(options, &Abort::new()).await
}

async fn failure(options: PostOptions) -> Error {
    post(options).await.err().expect("a failure")
}

#[tokio::test(start_paused = true)]
async fn a_busy_provider_is_asked_again() {
    let lost = || Err(fl_provider_wire::stream_error(FailureKind::Network, "lost"));
    let script = Script::new([
        answer(429, &[("retry-after", "3")], "slow down"),
        lost(),
        answer(
            200,
            &[("content-type", "text/event-stream")],
            "data: ok\n\n",
        ),
    ]);
    let told = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&told);
    let mut options = options(&script);
    options.on_rate_limit = Some(Arc::new(move |attempt, delay| {
        log.lock().expect("log").push((attempt, delay))
    }));
    options.headers = headers(&[("accept", "text/plain"), ("x-key", "k")]);
    let started = Instant::now();
    let response = post(options).await.expect("an answer");
    assert_eq!(response.text().await.expect("text"), "data: ok\n\n");
    assert_eq!(*told.lock().expect("told"), [(1, Duration::from_secs(3))]);
    let waited = started.elapsed().as_millis();
    assert!((3500..=4000).contains(&waited), "{waited}");

    let requests = script.requests.lock().expect("requests");
    assert_eq!(requests.len(), 3);
    assert_eq!(
        requests[2].body.as_deref(),
        Some(br#"{"b":1,"a":2}"#.as_slice())
    );
    let header = |name| {
        requests[2]
            .headers
            .get(name)
            .and_then(|value| value.to_str().ok())
    };
    assert_eq!(header("accept"), Some("text/plain"));
    assert_eq!(header("content-type"), Some("application/json"));
}

#[tokio::test(start_paused = true)]
async fn the_last_failure_is_reported_with_its_facts() {
    let body = json!({ "error": { "type": "overloaded_error", "message": "busy" } }).to_string();
    let script = Script::new((0..3).map(|_| answer(529, &[], &body)));
    let error = failure(options(&script)).await;
    assert_eq!(script.calls(), 3);
    assert_eq!(error.message, format!("provider returned 529: {body}"));
    assert_eq!(
        (error.code, error.status()),
        (codes::PROVIDER_FAILED, Some(529))
    );
    assert!(error.retry().allowed);
    let detail = detail(&error);
    assert_eq!(detail.origin, Origin::Transport(TransportReason::Http));
    assert_eq!(detail.provider_code.as_deref(), Some("overloaded_error"));
    assert_eq!(
        (detail.body.as_str(), detail.requested),
        (body.as_str(), true)
    );
}

#[tokio::test(start_paused = true)]
async fn what_cannot_get_better_is_sent_once() {
    let script = Script::new([answer(401, &[], "")]);
    let error = failure(options(&script)).await;
    assert_eq!(
        (error.message.as_str(), script.calls()),
        ("provider returned 401", 1)
    );
    assert!(!error.retry().allowed);

    let billing = json!({ "error": { "code": "insufficient_quota" } }).to_string();
    let script = Script::new([answer(429, &[], &billing)]);
    let error = failure(options(&script)).await;
    assert_eq!((error.retry().allowed, script.calls()), (false, 1));
    assert_eq!(detail(&error).limit_kind, Some(LimitKind::Billing));

    // A window of a subscription can be waited for, but not here.
    let script = Script::new([answer(429, &[("retry-after", "3600")], "")]);
    let started = Instant::now();
    let error = failure(options(&script)).await;
    assert_eq!((error.retry().allowed, script.calls()), (true, 1));
    assert_eq!(started.elapsed(), Duration::ZERO);
}

#[tokio::test(start_paused = true)]
async fn a_long_error_body_keeps_its_facts() {
    let filler = "You exceeded your current quota. ".repeat(100);
    let body = json!({ "error": {
        "code": 429, "message": filler, "status": "RESOURCE_EXHAUSTED",
        "details": [{ "retryDelay": "2s" }],
    } });
    let body = body.to_string();
    let script = Script::new([answer(429, &[], &body), answer(429, &[], &body)]);
    let started = Instant::now();
    let error = failure(PostOptions {
        retries: 1,
        ..options(&script)
    })
    .await;
    let detail = detail(&error);
    assert_eq!(detail.limit_kind, Some(LimitKind::Rate));
    let after = error.retry().after.expect("a wait").as_millis();
    assert!((1990..=2000).contains(&after), "{after}");
    assert_eq!(detail.body.len(), 2000);
    assert!((1990..=2000).contains(&started.elapsed().as_millis()));
}

#[tokio::test]
async fn a_prompt_that_is_too_long_is_recognized_by_its_words() {
    let anthropic =
        |message| json!({ "error": { "type": "invalid_request_error", "message": message } });
    let gemini = |message| json!({ "error": { "code": 400, "status": "INVALID_ARGUMENT", "message": message } });
    for (status, body) in [
        (
            400,
            anthropic("prompt is too long: 210000 tokens > 200000 maximum"),
        ),
        (200, anthropic("Request has too many tokens")),
        (
            400,
            gemini("The input token count exceeds the maximum number of tokens allowed."),
        ),
        (200, gemini("Request token count exceeds limit")),
        (
            400,
            json!({ "error": { "code": "context_length_exceeded", "message": "no" } }),
        ),
    ] {
        let script = Script::new([answer(status, &[JSON], &body.to_string())]);
        let error = failure(options(&script)).await;
        assert_eq!(
            (error.code, script.calls()),
            (codes::CONTEXT_OVERFLOW, 1),
            "{body}"
        );
        assert_eq!(
            detail(&error).provider_code.as_deref(),
            Some("context_length_exceeded")
        );
        assert_eq!((error.status(), error.retry().allowed), (Some(400), false));
        assert_eq!(failure_kind(&error), FailureKind::Context);
    }
}

#[tokio::test(start_paused = true)]
async fn an_answer_in_json_can_be_an_error() {
    let once = |body: serde_json::Value| {
        let script = Script::new([answer(200, &[JSON], &body.to_string())]);
        PostOptions {
            retries: 0,
            ..options(&script)
        }
    };
    let body = json!({ "error": { "message": "bad token k-1", "type": "server_error" } });
    let mut request = once(body);
    request.headers = headers(&[("x-api-key", "k-1")]);
    let error = failure(request).await;
    assert_eq!(
        error.message,
        "provider error: server_error: bad token [redacted]"
    );
    assert_eq!((error.status(), error.retry().allowed), (Some(502), true));

    let error = failure(once(json!({ "error": { "type": "rate_limit_error" } }))).await;
    assert_eq!((error.status(), error.retry().allowed), (Some(429), true));
    let error = failure(once(json!({ "error": { "type": "not_found" } }))).await;
    assert_eq!((error.status(), error.retry().allowed), (Some(400), false));
    let error = failure(once(json!({ "error": "model is loading" }))).await;
    assert_eq!(error.message, "provider error: model is loading");

    let whole = json!({ "error": null, "output": [] });
    let response = post(once(whole.clone())).await.expect("an answer");
    assert_eq!(response.header("content-type"), Some("application/json"));
    assert_eq!(response.text().await.expect("text"), whole.to_string());
}

#[tokio::test(start_paused = true)]
async fn a_known_limit_stops_the_next_request_before_it_is_sent() {
    let limited = [("retry-after", "120")];
    let script = Script::new([answer(503, &limited, ""), answer(429, &limited, "")]);
    let once = || PostOptions {
        retries: 0,
        ..scoped(&script, "http-known-limit")
    };
    failure(once()).await;
    failure(once()).await;
    let error = failure(once()).await;
    assert_eq!(script.calls(), 2);
    assert!(
        error.message.starts_with("provider rate limit active for "),
        "{error}"
    );
    assert_eq!((error.status(), error.retry().allowed), (Some(429), false));
    assert!(error.retry().after.expect("a wait") > Duration::from_secs(110));
    assert!(!detail(&error).requested);

    let body = json!({ "error": { "code": "model_quota_exhausted" } }).to_string();
    let script = Script::new([answer(429, &[], &body)]);
    failure(scoped(&script, "http-known-quota")).await;
    let error = failure(scoped(&script, "http-known-quota")).await;
    assert_eq!(
        error.message,
        "provider quota exhausted without a reset time"
    );
    assert_eq!(
        error.retry(),
        fl_base::error::Retry {
            allowed: false,
            after: None
        }
    );
    assert_eq!(
        detail(&error).provider_code.as_deref(),
        Some("model_quota_exhausted")
    );
    assert_eq!(script.calls(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_stop_ends_the_wait_between_attempts() {
    let script = Script::new([answer(500, &[("retry-after", "20")], "")]);
    let signal = Abort::new();
    let (result, ()) = tokio::join!(post_stream(options(&script), &signal), async {
        sleep(Duration::from_secs(1)).await;
        signal.cancel();
    });
    assert!(result.err().expect("a stop").is_cancelled());
    assert!(
        post_stream(options(&script), &signal)
            .await
            .err()
            .expect("a stop")
            .is_cancelled()
    );
    assert_eq!(script.calls(), 1);
}

#[test]
fn addresses_are_joined_without_doubling_their_version() {
    assert_eq!(
        endpoint("https://a.example/v1/", "/v1/messages"),
        "https://a.example/v1/messages"
    );
    assert_eq!(
        endpoint("https://a.example", "v1/messages"),
        "https://a.example/v1/messages"
    );
    assert_eq!(
        endpoint("https://a.example/v1", "/models"),
        "https://a.example/v1/models"
    );
    let pasted = " \"https://a.example/v1/chat/completions\" ";
    assert_eq!(normalize_base_url(pasted), "https://a.example/v1");
}

#[tokio::test]
async fn a_named_refusal_in_a_good_answer_is_asked_once() {
    for (kind, status) in [
        ("quota_exceeded", 429),
        ("usage_limit_exceeded", 429),
        ("model_error", 400),
    ] {
        let body = json!({ "error": { "type": kind, "message": "no" } });
        let script = Script::new([answer(200, &[JSON], &body.to_string())]);
        let error = failure(options(&script)).await;
        assert_eq!(
            (script.calls(), error.status(), error.retry().allowed),
            (1, Some(status), false),
            "{kind}"
        );
        assert_eq!(error.message, format!("provider error: {kind}: no"));
    }
}
