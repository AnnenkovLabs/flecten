use std::sync::Arc;

use fl_base::Error;
use fl_base::error::LimitKind;
use fl_events::todo::{TodoItem, TodoStatus};
use fl_prompt::goal::*;

fn goal(criteria: &[&str]) -> GoalState {
    let mut init = GoalInit::new("g1", "ship");
    init.criteria = criteria.iter().map(|c| (*c).to_owned()).collect();
    init.budget.max_attempts = Some(2);
    init.now = Arc::new(|| 100);
    GoalState::new(init).unwrap()
}

#[test]
fn completion_block_counts_only_as_plain_trailing_text() {
    let done = parse_completion_signal("Done.\n<summary>Shipped <summary>x</summary></summary>\n ");
    assert_eq!((done.text.as_str(), done.complete), ("Done.", true));
    assert_eq!(done.summary, "Shipped <summary>x</summary>");
    for quoted in [
        "```\n<complete>a</complete>",
        "> <summary>a</summary>",
        "say \"<summary>a</summary>",
        "<summary>a</summary> more",
    ] {
        assert!(!parse_completion_signal(quoted).complete, "{quoted}");
    }
    assert!(parse_completion_signal("<summary>Оновив пам'ять.</summary>").complete);
    assert!(parse_completion_signal("it's fine <complete>ok</complete>").complete);
    let inches =
        parse_completion_signal("24\" monitor verified.\n\n<summary><p>Done</p></summary>");
    assert_eq!(
        (inches.text.as_str(), inches.summary.as_str()),
        ("24\" monitor verified.", "<p>Done</p>")
    );
}

#[test]
fn goal_tracks_evidence_checklist_and_budget() {
    let mut state = goal(&["one", "two"]);
    let proof = GoalEvidence {
        detail: "tests pass".into(),
        criterion: Some(0),
    };
    state.add_evidence(proof).unwrap();
    assert_eq!(state.remaining_criteria(), ["two"]);
    assert!(
        state
            .add_evidence(GoalEvidence {
                detail: "x".into(),
                criterion: Some(9)
            })
            .is_err()
    );
    let todo = |content: &str, status| TodoItem {
        content: content.into(),
        status,
    };
    state.apply_todos(&[
        todo("three", TodoStatus::Pending),
        todo("four", TodoStatus::Completed),
    ]);
    assert_eq!(state.remaining_criteria(), ["three", "two"]);
    assert_eq!(state.evidence, ["tests pass", "Completed todo: four"]);
    assert_eq!(
        should_continue(&mut state, None).action,
        GoalAction::Continue
    );
    state.start();
    state.start();
    assert_eq!(
        should_continue(&mut state, None).action,
        GoalAction::Blocked
    );

    let mut state = goal(&["one"]);
    let turn = GoalTurnResult {
        complete: true,
        ..GoalTurnResult::default()
    };
    assert_eq!(
        should_continue(&mut state, Some(&turn)).action,
        GoalAction::Finish
    );
    state.reopen();
    assert!(!state.has_criteria());
}

fn policy() -> RetryPolicy {
    RetryPolicy::new(RetryPolicyOptions {
        base_delay_ms: 100,
        max_delay_ms: 1_000,
        jitter: 0.0,
        now: Arc::new(|| 1_000),
        ..RetryPolicyOptions::default()
    })
}

#[test]
fn failures_are_classified_by_code_limit_and_status() {
    use RetryFailureKind as Kind;
    let kind = |error: &Error| classify_failure(error).kind;
    let base = || Error::new(fl_base::codes::PROVIDER_FAILED, "no");
    assert_eq!(kind(&base().with_status(503)), Kind::Server);
    assert_eq!(kind(&base().with_status(400)), Kind::BadRequest);
    assert_eq!(kind(&base()), Kind::Unknown);
    assert_eq!(
        kind(&Error::limit("x", LimitKind::Weekly, None)),
        Kind::QuotaWeekly
    );
    let coded = base()
        .with_status(429)
        .with_data(serde_json::json!({ "providerCode": " Insufficient_Quota" }));
    assert_eq!(kind(&coded), Kind::Billing);
    let silent = base().with_data(serde_json::json!({ "reason": "timeout" }));
    assert_eq!(kind(&silent), Kind::Network);
    let limit = classify_failure(&Error::limit("x", LimitKind::FiveHour, Some(1_700_000_000)));
    assert_eq!(limit.reset_at, Some(1_700_000_000_000));
}

#[test]
fn retries_back_off_compact_twice_and_wait_for_limits() {
    use RetryFailureKind as Kind;
    let mut policy = policy();
    let server = RetryFailure::of(Kind::Server);
    let delays: Vec<u64> = (0..3)
        .map(|_| policy.decide(&server, None).delay_ms)
        .collect();
    assert_eq!(delays, [100, 200, 400]);
    let mut named = RetryFailure::of(Kind::Server);
    named.retry_after_ms = Some(60_000);
    assert_eq!(policy.decide(&named, Some(0)).delay_ms, 60_000);
    let tripped = policy.decide(&server, Some(0));
    assert_eq!(
        (tripped.retry, tripped.reason.as_str()),
        (false, "circuit breaker tripped")
    );

    policy.record_success();
    let context = RetryFailure::of(Kind::Context);
    assert_eq!(
        policy.decide(&context, None).compact,
        Some(CompactStage::Half)
    );
    assert_eq!(
        policy.decide(&context, None).compact,
        Some(CompactStage::Deep)
    );
    assert!(!policy.decide(&context, None).retry);

    assert!(
        !policy
            .decide(&RetryFailure::of(Kind::QuotaWeekly), None)
            .retry
    );
    for _ in 0..12 {
        assert!(
            policy
                .decide(&RetryFailure::of(Kind::RateLimit), None)
                .retry
        );
    }
    let last = policy.decide(&RetryFailure::of(Kind::RateLimit), None);
    assert_eq!(last.reason, "limit persisted after 12 waits");
}

#[test]
fn a_goal_asks_or_stays_blocked_with_its_reason() {
    use GoalAction as Action;
    let decision = |state: &mut GoalState, turn: Option<&GoalTurnResult>| {
        let decision = should_continue(state, turn);
        (decision.action, decision.reason)
    };
    let mut state = goal(&["one", "two"]);
    state.start();
    let user = GoalTurnResult {
        requires_user: true,
        reason: Some("choose a backend".into()),
        ..GoalTurnResult::default()
    };
    assert_eq!(
        decision(&mut state, Some(&user)),
        (Action::Ask, "choose a backend".into())
    );
    assert_eq!(decision(&mut state, None).1, "2 acceptance criteria remain");
    state.pause();
    assert_eq!(decision(&mut state, None).0, Action::Ask);
    state.resume();
    state.mark_blocked(Some("needs an API key".into()));
    assert_eq!(
        decision(&mut state, None),
        (Action::Blocked, "needs an API key".into())
    );
    state.mark_met(Some("shipped".into())).unwrap();
    assert_eq!(decision(&mut state, None).1, "goal is already met");
    assert!(state.remaining_criteria().is_empty());
}

#[test]
fn a_limit_waits_for_its_reset_and_names_why_it_stops() {
    use RetryFailureKind as Kind;
    let mut reset = RetryFailure::of(Kind::Quota5h);
    reset.reset_at = Some(19_000);
    let decision = policy().decide(&reset, Some(0));
    assert_eq!((decision.retry, decision.delay_ms), (true, 18_000));
    assert_eq!(decision.reason, "subscription limit reset window");

    let mut late = RetryFailure::of(Kind::QuotaWeekly);
    late.retry_after_ms = Some(3 * 86_400_000);
    let decision = policy().decide(&late, Some(0));
    assert_eq!((decision.retry, decision.delay_ms), (false, 3 * 86_400_000));
    assert_eq!(decision.reason, "limit resets later than the wait cap");

    for (kind, name) in [(Kind::Auth, "auth"), (Kind::Billing, "billing")] {
        let decision = policy().decide(&RetryFailure::of(kind), None);
        assert_eq!(
            decision.reason,
            format!("{name} failures are not retryable")
        );
    }

    let mut budget = policy();
    let network = RetryFailure::of(Kind::Network);
    assert_eq!(
        budget.decide(&network, Some(1)).reason,
        "retryable network failure"
    );
    assert_eq!(
        budget.decide(&network, Some(4)).reason,
        "retry budget exhausted after 4 attempts"
    );
}

#[test]
fn a_closing_block_may_span_lines_and_follow_a_quoted_one() {
    let done = parse_completion_signal("Done.\n<summary>\nShipped.\nChecks pass.\n</summary>\n\n");
    assert_eq!(
        (done.text.as_str(), done.summary.as_str()),
        ("Done.", "Shipped.\nChecks pass.")
    );
    let quoted = "Docs mention \"<complete>x</complete>\".";
    let done = parse_completion_signal(&format!("{quoted}\n<complete>real</complete>"));
    assert_eq!(
        (done.text.as_str(), done.summary.as_str()),
        (quoted, "real")
    );
    assert!(!parse_completion_signal("```\n<complete>a</complete>\n```").complete);
}
