use std::time::{Duration, Instant};

use fl_proto_services::restart_window::RestartWindow;
use fl_proto_services::review::{ReviewMode, ReviewRunRefInput, is_review_run_id};
use fl_proto_services::review_findings::{FindingStanding, finding_standing, score_findings};
use fl_proto_services::review_plan::review_plan_size;
use fl_proto_services::review_protocol::{ReviewAction, ReviewCommand};
use fl_proto_services::review_run::{ReviewFinding, ReviewVerdict};
use serde_json::json;

fn finding(severity: &str, verification: &str, confidence: u32, triage: &str) -> ReviewFinding {
    serde_json::from_value(json!({
        "id": "f1", "title": "t", "severity": severity, "confidence": confidence, "file": "a.ts",
        "startLine": 1, "endLine": 2, "evidence": "", "body": "", "preExisting": false, "lens": "",
        "sources": [{ "reviewer": "a", "model": "m" }, { "reviewer": "b", "model": "n" }],
        "anchored": true, "inChange": true, "verification": verification, "triage": triage,
    }))
    .unwrap()
}

#[test]
fn standing_score_and_verdict() {
    let confirmed = finding("high", "confirmed", 100, "open");
    assert_eq!(
        score_findings(std::slice::from_ref(&confirmed), ReviewMode::Panel),
        (82, ReviewVerdict::Attention)
    );
    let blocking = finding("critical", "confirmed", 100, "open");
    assert_eq!(
        score_findings(&[blocking], ReviewMode::Panel).1,
        ReviewVerdict::Blocking
    );
    let open = finding("critical", "unresolved", 100, "open");
    assert_eq!(
        score_findings(&[open], ReviewMode::Panel),
        (76, ReviewVerdict::Attention)
    );
    let dismissed = finding("critical", "confirmed", 100, "intended");
    assert_eq!(
        score_findings(&[dismissed], ReviewMode::Panel),
        (100, ReviewVerdict::Clean)
    );
    let single = finding("low", "unverified", 60, "open");
    assert_eq!(
        finding_standing(&single, ReviewMode::Single),
        FindingStanding::Weak
    );
    assert_eq!(
        finding_standing(&single, ReviewMode::Panel),
        FindingStanding::Question
    );
}

#[test]
fn plan_size_and_run_ids() {
    assert_eq!(
        review_plan_size(ReviewMode::Single, 3, 1, 10, false).total,
        1
    );
    assert_eq!(
        review_plan_size(ReviewMode::Panel, 3, 2, 10, false).total,
        4
    );
    let swarm = review_plan_size(ReviewMode::Swarm, 3, 2, 100, false);
    assert_eq!((swarm.shards, swarm.reviewers, swarm.total), (5, 35, 41));
    assert!(is_review_run_id("rv_abc123"));
    assert!(!is_review_run_id("../bad") && !is_review_run_id("rv_A"));
    assert!(ReviewRunRefInput::parse(json!({ "id": "rv_../x" })).is_err());
    let command =
        ReviewCommand::parse(json!({ "requestId": "1", "type": "review.get", "id": "rv_1" }))
            .unwrap();
    assert!(matches!(command.action, ReviewAction::Get(_)));
}

#[test]
fn a_crash_loop_spends_the_retry_budget() {
    let start = Instant::now();
    let mut window = RestartWindow::default();
    for seconds in [1, 2, 4, 8, 15] {
        window.ready_at_time(start);
        assert_eq!(
            window.next_delay_at(start),
            Some(Duration::from_secs(seconds))
        );
    }
    assert_eq!(window.next_delay_at(start), None);
    window.ready_at_time(start);
    assert_eq!(
        window.next_delay_at(start + Duration::from_secs(30)),
        Some(Duration::from_secs(1))
    );
}
