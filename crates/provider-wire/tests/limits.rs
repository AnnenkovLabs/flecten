use std::time::Duration;

use fl_base::Abort;
use fl_base::error::{LimitKind, codes};
use fl_base::time::now_ms;
use fl_provider_wire::{
    FailureKind, PostOptions, QuotaScope, RateLimitState, clear_provider_rate_limits, failure_kind,
    parse_rate_limit, parse_retry_after, post_stream, provider_error_code, rate_limit_delay,
    record_rate_limit,
};
use serde_json::{Value, json};

use crate::support::{Script, answer, headers};

const NOW: i64 = 1_800_000_000_000;

fn from_headers(list: &[(&str, &str)]) -> Option<RateLimitState> {
    parse_rate_limit(Some(429), Some(&headers(list)), None, NOW)
}

fn from_body(body: Value) -> Option<RateLimitState> {
    parse_rate_limit(Some(429), None, Some(&body), NOW)
}

/// Kind and milliseconds until the end of a limit.
fn facts(state: Option<RateLimitState>) -> (Option<LimitKind>, Option<i64>) {
    let state = state.expect("a state");
    assert!(state.limited);
    (state.kind, state.reset_at.map(|at| at - NOW))
}

#[test]
fn subscription_windows_come_from_headers() {
    let claude = |claim, reset| {
        from_headers(&[
            ("anthropic-ratelimit-unified-status", "rejected"),
            ("anthropic-ratelimit-unified-representative-claim", claim),
            ("anthropic-ratelimit-unified-reset", reset),
        ])
    };
    let five_hours = facts(claude("five_hour", "1800007200"));
    assert_eq!(five_hours, (Some(LimitKind::FiveHour), Some(7_200_000)));
    assert_eq!(
        facts(claude("seven_day_opus", "1800086400")).0,
        Some(LimitKind::Weekly)
    );

    let codex = from_headers(&[
        ("x-codex-primary-used-percent", "100"),
        ("x-codex-primary-window-minutes", "300"),
        ("x-codex-primary-reset-after-seconds", "1200"),
        ("x-codex-secondary-used-percent", "40"),
        ("x-codex-secondary-window-minutes", "10080"),
    ]);
    assert_eq!(facts(codex), (Some(LimitKind::FiveHour), Some(1_200_000)));
    let codex = from_headers(&[
        ("x-codex-primary-used-percent", "20"),
        ("x-codex-secondary-used-percent", "100"),
        ("x-codex-secondary-window-minutes", "10080"),
        ("x-codex-secondary-reset-at", "1800003600"),
    ]);
    assert_eq!(facts(codex), (Some(LimitKind::Weekly), Some(3_600_000)));
}

#[test]
fn bodies_name_the_kind_of_a_limit() {
    let usage = |seconds| {
        from_body(
            json!({ "error": { "type": "usage_limit_reached", "resets_in_seconds": seconds } }),
        )
    };
    assert_eq!(
        facts(usage(900)),
        (Some(LimitKind::FiveHour), Some(900_000))
    );
    assert_eq!(facts(usage(200_000)).0, Some(LimitKind::Weekly));
    let billing = from_body(json!({ "error": { "code": "Insufficient_Quota" } }));
    assert_eq!(facts(billing), (Some(LimitKind::Billing), None));
    let quota = json!({ "error": { "code": "model_quota_exhausted", "type": "rate_limit_error" } });
    let quota = from_body(quota).expect("a state");
    assert_eq!(quota.kind, Some(LimitKind::ModelQuota));
    assert_eq!(
        quota.provider_code.as_deref(),
        Some("model_quota_exhausted")
    );
    assert_eq!(
        parse_rate_limit(Some(402), None, None, NOW).and_then(|state| state.kind),
        Some(LimitKind::Billing)
    );
    assert_eq!(
        provider_error_code(&json!({ "error": { "type": "overloaded_error" } })).as_deref(),
        Some("overloaded_error")
    );
    assert_eq!(
        parse_rate_limit(Some(500), None, Some(&json!({ "error": {} })), NOW),
        None
    );
}

/// The OpenAI endpoint of Google answers with a list.
#[test]
fn an_error_body_can_be_a_list() {
    let body = json!([{ "error": {
        "code": 429,
        "status": "RESOURCE_EXHAUSTED",
        "details": [{ "retryDelay": "21s" }],
    } }]);
    let state = parse_rate_limit(Some(429), None, Some(&body), NOW);
    assert_eq!(facts(state), (Some(LimitKind::Rate), Some(21_000)));
    let quota = json!([{ "error": { "code": "insufficient_quota" } }]);
    assert_eq!(
        provider_error_code(&quota).as_deref(),
        Some("insufficient_quota")
    );
    assert_eq!(facts(from_body(quota)).0, Some(LimitKind::Billing));
    assert_eq!(provider_error_code(&json!([])), None);
}

/// The next prompt may be short, so what stops it is the limit and not its length.
#[tokio::test]
async fn a_limit_that_came_with_a_long_prompt_stays_a_limit() {
    let body = json!({ "error": { "code": "context_length_exceeded", "message": "too long" } });
    let limited = [("retry-after", "120")];
    let script = Script::new([answer(429, &limited, &body.to_string())]);
    let post = || async {
        let scope = QuotaScope {
            provider_id: "limits-long-prompt".into(),
            ..Default::default()
        };
        let options = PostOptions {
            scope: Some(scope),
            ..PostOptions::new("https://provider.example/v1", json!({}), script.clone())
        };
        let sent = post_stream(options, &Abort::new()).await;
        sent.err().expect("a failure")
    };
    assert_eq!(post().await.code, codes::CONTEXT_OVERFLOW);
    let error = post().await;
    assert_eq!(script.calls(), 1);
    assert_eq!(error.code, codes::PROVIDER_FAILED);
    assert_eq!(failure_kind(&error), FailureKind::RateLimit);
}

#[test]
fn a_reset_can_be_written_in_many_ways() {
    let body = |value: Value| {
        facts(from_body(
            json!({ "error": { "code": "rate_limited", "retry_after": value } }),
        ))
        .1
    };
    for (value, wait) in [
        (json!(30), Some(30_000)),
        (json!("5"), Some(5000)),
        (json!("12.5"), Some(12_500)),
        (json!("1m30s"), Some(90_000)),
        (json!("250ms"), Some(250)),
        (json!("1800000060"), Some(60_000)),
        (json!(1_800_000_060_000_i64), Some(60_000)),
        (json!("2027-01-15T08:01:00Z"), Some(60_000)),
        (json!("nope"), None),
    ] {
        assert_eq!(body(value.clone()), wait, "{value}");
    }
    let gemini = json!({ "error": {
        "code": 429, "status": "RESOURCE_EXHAUSTED",
        "details": [{ "reason": "x" }, { "retryDelay": "3s" }],
    } });
    assert_eq!(
        facts(from_body(gemini)),
        (Some(LimitKind::Rate), Some(3000))
    );

    let header = |name, value| facts(from_headers(&[(name, value)])).1;
    assert_eq!(header("x-ratelimit-reset-requests", "6m"), Some(360_000));
    assert_eq!(header("x-ratelimit-reset", "20"), Some(20_000));
    assert_eq!(
        header("anthropic-ratelimit-requests-reset", "2027-01-15T08:00:10Z"),
        Some(10_000)
    );
    assert_eq!(
        header("retry-after", "Fri, 15 Jan 2027 08:00:05 GMT"),
        Some(5000)
    );
    let wait = |value| parse_retry_after(value, NOW);
    assert_eq!(wait(" 1.5 "), Some(Duration::from_millis(1500)));
    assert_eq!(wait("Fri, 15 Jan 2027 07:00:00 GMT"), Some(Duration::ZERO));
    assert_eq!([wait(""), wait("soon"), wait("inf")], [None; 3]);
}

#[test]
fn a_budget_that_is_left_is_not_a_limit() {
    let list = [
        ("x-ratelimit-limit-requests", "100"),
        ("x-ratelimit-remaining-requests", "42"),
    ];
    let state = parse_rate_limit(Some(200), Some(&headers(&list)), None, NOW).expect("a state");
    assert_eq!((state.limited, state.kind), (false, None));
    let list = [
        ("x-ratelimit-remaining-requests", "0"),
        ("x-ratelimit-reset-requests", "2s"),
    ];
    let state = parse_rate_limit(Some(200), Some(&headers(&list)), None, NOW);
    assert_eq!(facts(state), (Some(LimitKind::Rate), Some(2000)));
}

#[test]
fn a_limit_stops_only_what_it_covers() {
    let scope = |model: &str, group: Option<&str>| QuotaScope {
        provider_id: "limits-scope".into(),
        model: Some(model.into()),
        group: group.map(Into::into),
    };
    let state = |kind| RateLimitState {
        limited: true,
        kind: Some(kind),
        provider_code: None,
        reset_at: Some(now_ms() + 60_000),
        retry_after: None,
        status: Some(429),
        updated_at: now_ms(),
    };
    let waits = |model, group| rate_limit_delay(&scope(model, group)) > Duration::from_secs(50);

    record_rate_limit(&scope("a", None), &state(LimitKind::ModelQuota));
    assert_eq!([waits("a", None), waits("b", None)], [true, false]);
    record_rate_limit(&scope("c", Some("premium")), &state(LimitKind::Rate));
    assert_eq!(
        [waits("d", Some("premium")), waits("d", Some("standard"))],
        [true, false]
    );
    record_rate_limit(&scope("b", None), &state(LimitKind::Weekly));
    assert!(waits("d", Some("standard")));

    clear_provider_rate_limits("limits-scope");
    assert_eq!(
        [waits("a", None), waits("d", Some("premium"))],
        [false, false]
    );
    let over = RateLimitState {
        reset_at: Some(now_ms() - 1),
        ..state(LimitKind::Rate)
    };
    record_rate_limit(&scope("a", None), &over);
    assert_eq!(rate_limit_delay(&scope("a", None)), Duration::ZERO);
}
