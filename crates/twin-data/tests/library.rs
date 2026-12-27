use fl_base::Abort;
use fl_base::testing::temp_dir;
use fl_proto_services::twin::{TwinCandidate, TwinEntry, TwinTeach};
use fl_twin_data::{
    TwinAdditions, TwinLibraryContent, TwinState, TwinStateStore, build_taught_twin_candidate,
    empty_twin_state, folder_name, merge_twin_additions,
};
use serde_json::{Value, json};

use crate::write;

fn case(id: &str, layer: &str) -> TwinCandidate {
    TwinCandidate::parse(json!({
        "id": id, "layer": layer, "area": {"type": "design", "subtype": "sites"},
        "summary": format!("Case {id}"), "content": "What happened", "appliesWhen": "Landing",
        "evidence": [{"sourceId": "flecten", "sessionId": "s", "reference": "r",
            "quote": "shorter", "digest": "d"}],
    }))
    .expect("a candidate")
}

fn entry(candidate: TwinCandidate) -> TwinEntry {
    TwinEntry {
        candidate,
        revision: 1,
        updated_at: "2026-01-01T00:00:00.000Z".into(),
    }
}

fn learn(state: &TwinState, id: &str) -> TwinState {
    let additions = TwinAdditions {
        candidates: vec![case(id, "case")],
        digests: vec![id.into()],
        retired: Vec::new(),
    };
    let merged = merge_twin_additions(state, &additions, 100, false).expect("room");
    TwinState {
        entries: merged.entries,
        processed: merged.processed,
        ..state.clone()
    }
}

fn ids(entries: &[TwinEntry]) -> Vec<&str> {
    entries.iter().map(|e| e.candidate.id.as_str()).collect()
}

#[test]
fn a_full_library_drops_hints_first_and_keeps_the_rest_for_review() {
    let state = TwinState {
        entries: vec![entry(case("hint", "hint")), entry(case("kept", "case"))],
        ..empty_twin_state()
    };
    let additions = TwinAdditions {
        candidates: vec![case("new", "case"), case("over", "case")],
        ..Default::default()
    };
    let merged = merge_twin_additions(&state, &additions, 2, false).expect("merged");
    assert_eq!(ids(&merged.entries), ["kept", "new"]);
    assert_eq!(merged.candidates, [case("over", "case")]);
    assert!(merge_twin_additions(&state, &additions, 0, true).is_err());
}

#[test]
fn newer_words_retire_a_pattern_but_no_case_or_rule() {
    let state = TwinState {
        entries: ["case", "pattern", "rule"]
            .map(|layer| entry(case(layer, layer)))
            .to_vec(),
        ..empty_twin_state()
    };
    let said = |at: i64| TwinAdditions {
        retired: ["case", "pattern", "rule"]
            .map(|id| (id.into(), at))
            .to_vec(),
        ..Default::default()
    };
    let merged = merge_twin_additions(&state, &said(1), 100, false).expect("merged");
    assert_eq!(ids(&merged.entries), ["case", "pattern", "rule"]);
    let merged = merge_twin_additions(&state, &said(i64::MAX), 100, false).expect("merged");
    assert_eq!(ids(&merged.entries), ["case", "rule"]);
}

#[test]
fn words_dropped_for_want_of_room_stay_unread() {
    let waiting = |index: usize| case(&format!("waiting-{index}"), "case");
    let state = TwinState {
        candidates: (0..100).map(waiting).collect(),
        entries: vec![entry(case("kept", "case"))],
        ..empty_twin_state()
    };
    let mut lost = case("lost", "case");
    lost.evidence[0].digest = "lost-words".into();
    let additions = TwinAdditions {
        candidates: vec![lost],
        digests: vec!["lost-words".into(), "judged".into()],
        ..Default::default()
    };
    let merged = merge_twin_additions(&state, &additions, 1, false).expect("merged");
    assert_eq!(merged.processed, ["judged"]);
}

#[test]
fn a_taught_rule_has_the_stable_identity() {
    let taught = TwinTeach::parse(json!({"summary": "s", "content": "c", "appliesWhen": "w"}))
        .expect("a lesson");
    let made = build_taught_twin_candidate(&taught);
    let written = r#"{"summary":"s","content":"c","appliesWhen":"w"}"#;
    assert_eq!(made.id, fl_base::hash::sha256_hex(written.as_bytes())[..40]);
    assert_eq!(made.voice, "c");
}

#[test]
fn names_in_scripts_without_case_stay_apart() {
    assert_eq!(folder_name("Web Sites!"), "web-sites");
    assert_eq!(folder_name("设计"), "设计");
    assert_eq!(folder_name("../.."), "other");
}

#[tokio::test]
async fn two_projects_share_one_library_and_forgotten_cases_leave_the_disk() {
    let root = temp_dir();
    let store = |name: &str| TwinStateStore::new(&root.join(name), Some(&root));
    let (one, two) = (store("one"), store("two"));
    let first = one.load().await.expect("one");
    let second = two.load().await.expect("two");
    let saved = one.save(first.clone(), learn(&first, "from-one"), Abort::new());
    let first = saved.await.expect("saved");
    let enabled = TwinState {
        enabled: true,
        ..learn(&second, "from-two")
    };
    let second = two
        .save(second, enabled, Abort::new())
        .await
        .expect("saved");
    assert_eq!(ids(&second.entries), ["from-one", "from-two"]);

    let TwinLibraryContent { entries, processed } =
        one.library.changed().await.expect("read").expect("moved");
    assert_eq!(processed, ["from-one", "from-two"]);
    let story = one.library.folder.join("design/sites/cases/from-two.md");
    assert!(story.exists());
    let current = TwinState {
        entries,
        processed,
        ..first
    };
    let mut forgotten = current.clone();
    forgotten.entries.retain(|e| e.candidate.id != "from-two");
    one.save(current, forgotten, Abort::new())
        .await
        .expect("saved");
    assert!(!story.exists());
    let index = std::fs::read_to_string(one.library.folder.join("index.md")).expect("index");
    assert!(index.contains("- design (1): sites (1)"));
}

#[tokio::test]
async fn an_old_project_file_moves_its_entries_to_the_library() {
    let root = temp_dir();
    let path = root.join(".flecten/twin.json");
    let old = serde_json::to_value(entry(case("old", "hint"))).expect("json");
    let file = json!({"version": 2, "enabled": true, "sourceIds": ["liquid"], "candidates": [],
        "training": {"state": "learning", "message": "", "sessions": 0, "messages": 0,
            "usage": {"input": 0, "output": 0, "cached": 0}, "provider": "", "model": ""},
        "entries": [old], "processed": ["hash"]});
    write(&path, &file.to_string());
    let store = TwinStateStore::new(&root, Some(&root));
    let state = store.load().await.expect("state");
    assert!(state.enabled);
    assert!(state.processed.is_empty());
    assert_eq!(ids(&state.entries), ["old"]);
    let written = std::fs::read_to_string(&path).expect("file");
    assert!(written.starts_with(r#"{"version":3,"enabled":true,"sourceIds":["flecten"],"#));
    let written: Value = serde_json::from_str(&written).expect("json");
    assert_eq!(written["training"]["state"], "cancelled");
    assert!(root.join(".flecten/twin.json.v2.bak").exists());
}

#[tokio::test]
async fn a_case_is_told_whole_and_a_rule_applies_everywhere() {
    let root = temp_dir();
    let store = TwinStateStore::new(&root.join("one"), Some(&root));
    let mut story = case("site", "case");
    story.before = "color: #fff".into();
    story.after = "color: #eee".into();
    let taught = TwinTeach::parse(
        json!({"summary": "Keep files", "content": "Never delete.", "appliesWhen": "Always"}),
    )
    .expect("a lesson");
    let state = store.load().await.expect("state");
    let next = TwinState {
        entries: vec![entry(story), entry(build_taught_twin_candidate(&taught))],
        ..state.clone()
    };
    store.save(state, next, Abort::new()).await.expect("saved");
    let read = |name: &str| std::fs::read_to_string(store.library.folder.join(name)).expect(name);
    assert!(read("common.md").contains("Keep files"));
    let told = read("design/sites/cases/site.md");
    for part in ["color: #fff", "shorter", "color: #eee"] {
        assert!(told.contains(part), "{part}: {told}");
    }
}
