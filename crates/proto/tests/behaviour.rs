use std::collections::HashSet;

use fl_proto::difficulty::{Difficulty, last_difficulty};
use fl_proto::inline_images::ImageLabelAllocator;
use fl_proto::model_draft::merge_model_draft;
use fl_proto::model_variants::effort_families;
use fl_proto::onboarding::{
    OnboardingState, OnboardingStepId, is_onboarding_required, merge_completed_onboarding_steps,
    pending_onboarding_steps,
};
use fl_proto::provider_url::clean_provider_base_url;
use fl_proto::question::{
    QuestionAnswer, QuestionItem, format_question_answers, format_question_dismissal,
};
use fl_proto::reasoning_effort::{ReasoningEffort, nearest_reasoning_effort};
use fl_proto::session_state::{SessionState, newer_session_state};
use fl_proto::task_progress::{TaskProgress, project_task_progress};
use fl_proto::telemetry::telemetry_event_category;
use serde_json::{Value, json};

#[test]
fn public_hosts_that_start_like_private_addresses_stay_on_https() {
    let url = clean_provider_base_url("10.example.com/v1").unwrap();
    assert_eq!(url.base_url, "https://10.example.com/v1");
}

#[test]
fn a_size_just_under_a_unit_moves_to_the_next_one() {
    assert_eq!(
        fl_proto::file_preview::format_file_size(1_048_575),
        "1.0 MB"
    );
}

#[test]
fn question_text_the_model_reads() {
    let item =
        QuestionItem::parse(json!({"id": "a", "header": "H", "question": "Q?", "options": []}))
            .unwrap();
    let answer = QuestionAnswer::parse(
        json!({"id": "a", "values": ["X (Recommended)", " "], "customText": "Y"}),
    )
    .unwrap();
    let text = format_question_answers(
        std::slice::from_ref(&item),
        &[answer],
        Some(" n "),
        "User answered:",
    );
    assert_eq!(text, "User answered:\n- H (Q?): X, Y\nNote: n");
    assert_eq!(
        format_question_dismissal(&[item], None),
        "User dismissed the background question (H) without answering. Proceed with sensible defaults."
    );
}

#[test]
fn progress_drifts_toward_its_ceiling() {
    let progress = TaskProgress::parse(json!({
        "taskId": "t", "revision": 1, "status": "running", "phase": "working", "basis": "steps",
        "rounds": 0, "check": "absent", "reviewed": false, "value": 0.5, "confirmed": 0.5,
        "at": 1000, "startedAt": 0, "activeMs": 10, "drift": {"ceiling": 0.95, "tauMs": 100},
        "eta": {"lowMs": 5, "highMs": 50}
    }))
    .unwrap();
    let view = project_task_progress(&progress, 1_000_000);
    assert_eq!((view.percent, view.eta), (95, None));
    assert_eq!(project_task_progress(&progress, 1000).percent, 50);
    let written = serde_json::to_string(&progress).unwrap();
    assert!(written.contains("\"activeMs\":10,"), "{written}");
}

#[test]
fn an_older_state_never_replaces_a_newer_one() {
    let state = |epoch: &str, revision: u64| {
        SessionState::parse(json!({"sessionId": "s", "epoch": epoch, "revision": revision, "phase": "idle",
            "running": false, "interrupted": false, "turns": 0, "queue": [], "approvals": [], "jobs": []}))
        .unwrap()
    };
    let old = state("000000000000001-00000001-a", 9);
    let new = state("000000000000002-00000001-b", 1);
    let none = HashSet::new();
    assert!(newer_session_state(Some(&old), &new, &none));
    assert!(!newer_session_state(Some(&new), &old, &none));
    assert!(!newer_session_state(Some(&new), &new, &none));
    assert!(!newer_session_state(
        None,
        &new,
        &HashSet::from([new.epoch.clone()])
    ));
}

#[test]
fn small_rules() {
    use ReasoningEffort::{High, Low, Medium, Xhigh};
    assert_eq!(nearest_reasoning_effort(Medium, &[High, Low]), Some(Low));
    assert_eq!(
        nearest_reasoning_effort(Xhigh, &[Low, Medium, High]),
        Some(High)
    );
    assert_eq!(nearest_reasoning_effort(Medium, &[]), None);

    let ids: Vec<String> = ["a-low", "a-high", "b-max"].map(String::from).to_vec();
    let families = effort_families(&ids, &|id| id == "b-max");
    assert_eq!(families.len(), 2);
    assert_eq!(families["a-high"], "a");

    let mut labels = ImageLabelAllocator::new(&["Image 1"], &["Image 2"]);
    assert_eq!(labels.allocate(Some("Image 1")), "Image 3");
    assert_eq!(labels.allocate(Some("Image 2")), "Image 2");

    let events = [
        json!({"type": "session.started", "difficulty": "flash"}),
        json!({"type": "worker.event", "event": {"type": "session.started", "difficulty": "cardinal"}}),
        json!({"type": "session.started"}),
    ];
    assert_eq!(last_difficulty(&events), Difficulty::Cardinal);

    let map = |value: Value| value.as_object().unwrap().clone();
    let merged = merge_model_draft(
        &map(json!({"a": {"x": 1, "y": 2, "z": 3}, "gone": {}, "kept": {}})),
        &map(json!({"a": {"x": 5, "z": 3}})),
        &map(json!({"a": {"x": 1, "y": 2, "z": 3}, "gone": {}})),
    );
    assert_eq!(
        Value::Object(merged).to_string(),
        r#"{"a":{"x":5,"z":3},"kept":{}}"#
    );
}

#[test]
fn limits_count_whole_characters() {
    let len = |text: String| fl_proto::check::len(&text, 1, 80, "", "name").is_ok();
    assert!(len("\u{1f642}".repeat(80)));
    assert!(!len("\u{1f642}".repeat(81)));
}

#[test]
fn an_introduction_shows_only_what_a_person_has_not_seen() {
    let state = |completed, steps: Option<&[OnboardingStepId]>| OnboardingState {
        completed,
        completed_steps: steps.map(<[_]>::to_vec),
    };
    let names = |steps: Vec<OnboardingStepId>| json!(steps);
    let pending =
        |state, connected, full| names(pending_onboarding_steps(Some(&state), connected, full));
    let all = json!(["provider", "theme", "telemetry"]);
    assert_eq!(pending(state(false, None), false, false), all);
    assert_eq!(
        pending(state(false, None), true, false),
        json!(["theme", "telemetry"])
    );
    // Finished before there were steps: the theme came later.
    for connected in [false, true] {
        assert_eq!(
            pending(state(true, None), connected, false),
            json!(["theme"])
        );
    }
    assert!(
        is_onboarding_required(Some(&state(false, None)))
            && is_onboarding_required(Some(&state(true, None)))
    );
    let merged = merge_completed_onboarding_steps(
        Some(&state(true, None)),
        &[OnboardingStepId::Theme],
        false,
    );
    let done = state(true, Some(&merged));
    assert_eq!(names(merged), all);
    assert!(!is_onboarding_required(Some(&done)));
    assert_eq!(pending(done.clone(), true, false), json!([]));
    assert_eq!(pending(done, true, true), all);
}

#[test]
fn errors_are_diagnostics_and_the_rest_is_usage() {
    for (events, category) in [
        (
            ["app.crashed", "tool.failed", "provider.retry", "ui.error"],
            "diagnostics",
        ),
        (
            [
                "ui.screen_viewed",
                "ui.action",
                "feature.ide",
                "run.started",
            ],
            "usage",
        ),
    ] {
        assert!(
            events
                .iter()
                .all(|event| telemetry_event_category(event).as_str() == category)
        );
    }
}
