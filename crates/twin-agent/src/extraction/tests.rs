use fl_proto_services::twin::TwinSourceId;
use serde_json::json;

use super::*;

fn message(id: &str, text: &str, before: Option<&str>) -> SourceMessage {
    SourceMessage {
        id: id.to_owned(),
        source_id: TwinSourceId::Claude,
        session_id: "s2".to_owned(),
        reference: format!("a:{}", &id[1..]),
        text: text.to_owned(),
        digest: format!("d{}", &id[1..]),
        preceding_assistant: before.map(str::to_owned),
        before: None,
        after: None,
        said_at: Some(200),
    }
}

fn known(id: &str, layer: TwinLayer) -> TwinCandidate {
    TwinCandidate {
        id: id.to_owned(),
        kind: TwinKind::Lesson,
        layer,
        area: None,
        before: String::new(),
        after: String::new(),
        basis: Vec::new(),
        reaction: TwinReaction::Like,
        strength: 1,
        voice: String::new(),
        summary: "s".to_owned(),
        content: "c".to_owned(),
        applies_when: "w".to_owned(),
        evidence: vec![TwinEvidence {
            source_id: TwinSourceId::Codex,
            session_id: "s1".to_owned(),
            reference: "r".to_owned(),
            quote: "q".to_owned(),
            digest: "d".to_owned(),
            preceding_assistant: None,
            said_at: Some(100),
        }],
    }
}

fn batch() -> Vec<SourceMessage> {
    let words = "Опять пять шагов?\nОдин экран.";
    vec![
        message("m1", words, Some("Built five steps")),
        message("m2", "plain", None),
    ]
}

fn proposed(id: &str, quote: &str) -> Value {
    json!({
        "reaction": "calm", "strength": 1, "summary": "Plain", "content": "Plain",
        "appliesWhen": "Always", "evidence": [{ "sourceMessageId": id, "quote": quote }],
    })
}

#[test]
fn keeps_what_a_quote_supports_under_a_stable_name() {
    let pattern = json!({
        "layer": "pattern", "type": " Web Design ", "subtype": "Checkout", "reaction": "anger",
        "strength": 3, "voice": "Опять?", "summary": "One screen", "content": "Use one screen",
        "appliesWhen": "Checkout", "before": "five", "after": "one",
        "basis": ["case-1", "nope", "case-1"], "contradicts": ["hint-1", "case-1"],
        // The wrong message and other white space: the words are still those of the user.
        "evidence": [{ "sourceMessageId": "m2", "quote": "пять   шагов? Один" }],
    });
    let answer = json!({
        "candidates": [pattern, proposed("m2", "plain"), proposed("m2", "never said")],
    });
    let known = [
        known("case-1", TwinLayer::Case),
        known("hint-1", TwinLayer::Hint),
    ];
    let accepted = accept_extraction(answer, &batch(), &known, &[], false).unwrap();
    assert_eq!(accepted.retired, [("hint-1".to_owned(), 200)]);
    // Libraries on disk have these names.
    let names: Vec<&str> = accepted.candidates.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(
        names,
        [
            "22090654f63b7e6864fae95dc94efc6697b4bc34",
            "5f7dadbf0f670be4037227fde5d461ee178310d1",
        ]
    );
    let pattern = &accepted.candidates[0];
    assert_eq!(pattern.layer, TwinLayer::Pattern);
    assert_eq!(pattern.basis, ["case-1"]);
    assert_eq!(pattern.evidence[0].quote, batch()[0].text);
    let area = pattern.area.as_ref().unwrap();
    assert_eq!(area.area_type, "web design");
}

#[test]
fn one_session_makes_no_pattern_and_a_credential_no_candidate() {
    let mut single = proposed("m2", "plain");
    single["layer"] = "pattern".into();
    let mut leaking = proposed("m2", "plain");
    leaking["content"] = "Use the key hunter2-secret".into();
    let answer = json!({ "candidates": [single, leaking] });
    let secrets = ["hunter2-secret".to_owned()];
    let accepted = accept_extraction(answer, &batch(), &[], &secrets, false).unwrap();
    assert_eq!(accepted.candidates.len(), 1);
    assert_eq!(accepted.candidates[0].layer, TwinLayer::Case);
}

#[test]
fn a_made_up_quote_fails_the_only_batch() {
    let answer = || json!({ "candidates": [proposed("m2", "never said")] });
    let error = accept_extraction(answer(), &batch(), &[], &[], true).unwrap_err();
    assert!(
        error
            .message
            .contains("does not occur in its named user source")
    );
    let skipped = accept_extraction(answer(), &batch(), &[], &[], false).unwrap();
    assert!(skipped.candidates.is_empty());
}

#[test]
fn unknown_fields_and_layers_are_refused() {
    for (key, value) in [("mood", json!("odd")), ("layer", json!("hint"))] {
        let mut wrong = proposed("m2", "plain");
        wrong[key] = value;
        let answer = json!({ "candidates": [wrong] });
        assert!(accept_extraction(answer, &batch(), &[], &[], false).is_err());
    }
}

#[test]
fn the_format_is_strict() {
    let format = extraction_format();
    assert_eq!(format.name, "twin_extraction");
    assert_eq!(serde_json::to_value(&format).unwrap()["strict"], true);
    assert_eq!(format.schema["required"], json!(["candidates"]));
}

#[test]
fn older_words_disprove_nothing_newer_and_a_broken_candidate_is_lost_alone() {
    let mut newer = known("pattern-1", TwinLayer::Pattern);
    newer.evidence[0].said_at = Some(300);
    let mut older = proposed("m2", "plain");
    older["layer"] = "rule".into();
    older["contradicts"] = json!(["pattern-1"]);
    let mut long = proposed("m2", "plain");
    long["summary"] = "x".repeat(301).into();
    let answer = json!({ "candidates": [long, older] });
    let accepted = accept_extraction(answer, &batch(), &[newer], &[], false).unwrap();
    assert!(accepted.retired.is_empty());
    assert_eq!(accepted.candidates.len(), 1);
    assert_eq!(accepted.candidates[0].layer, TwinLayer::Case);
}

#[test]
fn a_remark_is_a_rule_only_with_the_words_that_say_it_always_holds() {
    let said = [message("m1", "Из кнопки убери тень, и так всегда.", None)];
    for (standing, layer) in [
        ("и так всегда", TwinLayer::Rule),
        ("", TwinLayer::Case),
        ("from now on", TwinLayer::Case),
    ] {
        let mut rule = proposed("m1", "убери тень");
        rule["layer"] = "rule".into();
        rule["standing"] = standing.into();
        let answer = json!({ "candidates": [rule] });
        let accepted = accept_extraction(answer, &said, &[], &[], false).unwrap();
        assert_eq!(accepted.candidates[0].layer, layer, "{standing}");
    }
}
