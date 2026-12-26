use fl_proto_services::twin::TwinPhase;
use serde_json::json;

use super::*;

fn entry(id: &str, fields: serde_json::Value) -> TwinEntry {
    let mut entry = json!({
        "id": id, "kind": "lesson", "layer": "rule", "before": "", "after": "", "basis": [],
        "reaction": "like", "strength": 1, "voice": "", "summary": "s", "content": "x",
        "appliesWhen": "y", "revision": 1, "updatedAt": "2026-01-01T00:00:00.000Z",
        "evidence": [{
            "sourceId": "flecten", "sessionId": "s", "reference": "r", "quote": "q", "digest": "d",
        }],
    });
    let fields = fields.as_object().unwrap().clone();
    entry.as_object_mut().unwrap().extend(fields);
    serde_json::from_value(entry).unwrap()
}

fn input(phase: TwinPhase) -> TwinDelegateInput {
    TwinDelegateInput {
        phase,
        user_messages: Vec::new(),
        task: String::new(),
        directive: String::new(),
        result: None,
        chat_id: None,
        since: None,
        areas: None,
    }
}

#[test]
fn tells_what_changed_and_where_to_look() {
    let area = |area_type: &str, subtype: Option<&str>| TwinArea {
        area_type: area_type.to_owned(),
        subtype: subtype.map(str::to_owned),
    };
    let input = TwinDelegateInput {
        user_messages: vec!["a".to_owned(), "b\"c".to_owned()],
        task: "Build".to_owned(),
        directive: "One screen".to_owned(),
        result: Some("Done".to_owned()),
        chat_id: Some("s1".to_owned()),
        since: Some("12".to_owned()),
        areas: Some(vec![
            area("web design", Some("checkout")),
            area("code", None),
        ]),
        ..input(TwinPhase::Final)
    };
    let entries = [
        entry(
            "r1",
            json!({ "content": "Be brief", "appliesWhen": "Always", "voice": "Короче" }),
        ),
        entry(
            "r2",
            json!({ "content": "No wall", "appliesWhen": "Checkout" }),
        ),
        entry(
            "c1",
            json!({ "layer": "case", "area": { "type": "web design", "subtype": "checkout" } }),
        ),
    ];
    let places = WakePlaces {
        trajectory: Some(Path::new("/p/events.jsonl")),
        library: Path::new("/h/library"),
        desk: Path::new("/p/desk"),
        browser: false,
    };
    let block = |title: &str, text: &str| format!("\n\n## {title}\n\n\n```text\n{text}\n```");
    let expected = [
        "# Moment: final\n\nOne screen\n\n- Trajectory: /p/events.jsonl\n\
         - New since you last looked: steps after 12\n- Library: /h/library\n- Desk: /p/desk\n\
         - Browser: not available\n- Areas so far: web design / checkout, code"
            .to_owned(),
        block("Task", "Build"),
        block("My messages in this chat, oldest first", r#"["a","b\"c"]"#),
        block("The reply I see in the chat", "Done"),
        block("Library types", "- web design (1): checkout (1)"),
        block(
            "My rules for everything",
            "- `r1` Be brief (Always) In my words: Короче\n- `r2` No wall (Checkout)",
        ),
    ];
    let message = wake_message(&input, &entries, &places).unwrap();
    assert_eq!(message, expected.concat());
}

#[test]
fn an_empty_library_and_an_unknown_chat_are_named() {
    let places = WakePlaces {
        trajectory: None,
        library: Path::new("/h/library"),
        desk: Path::new("/p/desk"),
        browser: true,
    };
    let message = wake_message(&input(TwinPhase::Prepare), &[], &places).unwrap();
    assert!(message.starts_with(
        "# Moment: prepare\n\n- Trajectory: not available for this chat\n- Library: /h/library\n"
    ));
    assert!(message.ends_with("## Library types\n\n\n```text\nEmpty so far.\n```"));
    assert!(message.contains("- Browser: available\n"));
}

#[test]
fn the_newest_messages_fit_first() {
    let messages = ["x".repeat(6000), "y".repeat(6000), "z".to_owned()];
    let kept = recent(&messages);
    let sizes: Vec<usize> = kept.iter().map(|text| text.len()).collect();
    assert_eq!(sizes, [3999, 6000, 1]);
}
