use fl_base::error::LimitKind;
use fl_config::FailoverConfig;
use fl_provider_wire::{
    FailureKind, Origin, ProviderError, build_failover_plan, failure_kind, provider_failure,
};

use crate::lab::{refusal, target};

#[test]
fn a_plan_names_every_target_once() {
    let settings = FailoverConfig {
        providers: vec![target("b", "x"), target("a", "m2"), target("b", "x")],
        ..Default::default()
    };
    let own = ["m2".to_owned(), "m1".to_owned(), "m3".to_owned()];
    let primary = target("a", "m1");
    let plan = build_failover_plan(&primary, Some(&settings), &own);
    let expected = [
        target("a", "m1"),
        target("a", "m2"),
        target("a", "m3"),
        target("b", "x"),
    ];
    assert_eq!(plan, expected);
    let disabled = FailoverConfig {
        enabled: false,
        ..settings
    };
    assert_eq!(
        build_failover_plan(&primary, Some(&disabled), &own),
        [target("a", "m1")]
    );
    assert_eq!(build_failover_plan(&primary, None, &own[..1]).len(), 2);
}

#[test]
fn failures_are_sorted_by_code_limit_and_status() {
    let http = |status, code: Option<&str>, limit_kind| {
        let detail = ProviderError {
            provider_code: code.map(Into::into),
            limit_kind,
            ..refusal(status)
        };
        failure_kind(&detail.error("x"))
    };
    assert_eq!(http(429, None, None), FailureKind::RateLimit);
    assert_eq!(
        http(429, Some("resource_exhausted"), Some(LimitKind::Rate)),
        FailureKind::RateLimit
    );
    assert_eq!(
        http(429, None, Some(LimitKind::ModelQuota)),
        FailureKind::Quota
    );
    assert_eq!(http(403, Some("quota_5h"), None), FailureKind::Quota);
    assert_eq!(
        http(400, Some("request_too_large"), Some(LimitKind::Rate)),
        FailureKind::Context
    );
    let by_status = [402, 413, 403, 408, 425, 529, 422, 418].map(|status| http(status, None, None));
    use FailureKind::*;
    assert_eq!(
        by_status,
        [
            Quota, Context, Auth, Timeout, Server, Server, Invalid, Unknown
        ]
    );

    let stream = |kind, code: Option<&str>| {
        let detail = ProviderError {
            provider_code: code.map(Into::into),
            ..ProviderError::new(Origin::Stream(kind))
        };
        failure_kind(&detail.error("x"))
    };
    assert_eq!(stream(RateLimit, Some("usage_limit_reached")), Quota);
    assert_eq!(stream(Unknown, Some("content_policy_violation")), Invalid);
    assert_eq!(stream(Unknown, None), Unknown);
    assert_eq!(stream(Server, Some("overloaded_error")), Server);

    let quota = ProviderError {
        limit_kind: Some(LimitKind::Weekly),
        ..refusal(429)
    };
    let failure = provider_failure(quota.error("limited"));
    assert_eq!(
        (failure.status(), failure.retry().allowed),
        (Some(429), false)
    );
    assert_eq!(failure_kind(&provider_failure(failure)), Quota);
}
