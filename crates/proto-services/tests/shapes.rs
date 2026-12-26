use fl_proto_services::agent_cards::{AgentCard, read_card};
use fl_proto_services::atlas::{AtlasCanvas, AtlasCard, AtlasFrontmatter};
use fl_proto_services::chats::ChatsArgs;
use fl_proto_services::computers::ComputerProject;
use fl_proto_services::lines::{LinesLine, LinesLinePatch, LinesReactArgs, LinesSayResult};
use fl_proto_services::schedule::ScheduleSave;
use fl_proto_services::twin::{TwinArea, TwinConfigure, TwinEntry, TwinSourceId, check_twin_areas};
use serde_json::{Value, json};

#[test]
fn only_the_card_tools_draw_their_own_cards() {
    let data = json!({ "kind": "chapter_card", "title": "Tests" });
    assert!(matches!(
        read_card(Some("mark_chapter"), &data),
        Some(AgentCard::ChapterCard { .. })
    ));
    assert!(read_card(Some("send_file"), &data).is_none());
    assert!(read_card(Some("mcp_tool"), &data).is_none());
    assert!(read_card(None, &data).is_none());
}

#[test]
fn loose_shapes_keep_unknown_keys_and_fill_defaults() {
    let page = json!({ "title": "A", "created": "c", "updated": "u", "mine": [1] });
    let page = AtlasFrontmatter::parse(page).unwrap();
    assert_eq!(
        serde_json::to_string(&page).unwrap(),
        r#"{"title":"A","type":"page","author":"user","created":"c","updated":"u","mine":[1]}"#
    );
    let card =
        json!({ "id": "c", "title": "t", "status": "s", "createdAt": "a", "updatedAt": "b" });
    let card = serde_json::to_value(AtlasCard::parse(card).unwrap()).unwrap();
    assert_eq!(card["projectPath"], Value::Null);
    assert_eq!(card["priority"], "normal");
    let canvas = r#"{"nodes":[{"id":"n","x":0,"y":1.5,"width":10,"height":10,"type":"text","text":"hi","own":1}],"edges":[],"v":2}"#;
    let parsed = AtlasCanvas::parse(serde_json::from_str(canvas).unwrap()).unwrap();
    assert_eq!(serde_json::to_string(&parsed).unwrap(), canvas);
    let broken = json!({ "nodes": [{ "id": "n", "x": 0, "y": 0, "width": 1, "height": 1, "type": "link" }] });
    assert!(AtlasCanvas::parse(broken).is_err());
    let project = json!({ "path": "/a", "projectRoot": null, "name": "a", "trust": "trusted",
        "repository": null, "sessions": [{ "id": "s", "title": "x" }], "extra": true });
    let parsed = ComputerProject::parse(project.clone()).unwrap();
    assert_eq!(serde_json::to_value(parsed).unwrap(), project);
}

#[test]
fn lines_reads_old_models_and_old_reasons() {
    let line = |model: Value| {
        LinesLine::parse(json!({ "id": "a-b", "name": "n", "createdAt": "c", "model": model }))
    };
    let model = line(json!("openai/gpt/x")).unwrap().model.unwrap();
    assert_eq!(
        (model.provider.as_str(), model.model.as_str()),
        ("openai", "gpt/x")
    );
    assert!(line(json!("nothing")).unwrap().model.is_none());
    assert!(line(json!({ "provider": "" })).is_err());
    let patch = LinesLinePatch::parse(json!({ "model": null })).unwrap();
    assert_eq!(
        serde_json::to_value(patch).unwrap(),
        json!({ "model": null })
    );
    assert!(LinesLinePatch::parse(json!({ "id": "x" })).is_err());
    let result = json!({ "delivered": false, "proactive": true, "held": "gone" });
    assert_eq!(LinesSayResult::parse(result).unwrap().held, None);
    for (emoji, ok) in [
        ("", true),
        ("\u{1F44D}\u{1F3FD}", true),
        ("\u{1F1FA}\u{1F1E6}", true),
        ("ok", false),
        ("\u{1F44D}\u{1F44D}", false),
    ] {
        assert_eq!(
            LinesReactArgs::parse(json!({ "emoji": emoji })).is_ok(),
            ok,
            "{emoji}"
        );
    }
}

#[test]
fn twin_shapes() {
    let config =
        TwinConfigure::parse(json!({ "sourceIds": ["liquid"], "trainingModel": null })).unwrap();
    assert_eq!(config.source_ids, Some(vec![TwinSourceId::Flecten]));
    assert_eq!(config.training_model, Some(None));
    let entry = json!({ "id": "e", "summary": "s", "content": "c", "appliesWhen": "a",
        "evidence": [{ "sourceId": "codex", "sessionId": "s", "reference": "r", "quote": "q", "digest": "d" }],
        "revision": 1, "updatedAt": "u" });
    let parsed = TwinEntry::parse(entry.clone()).unwrap();
    assert_eq!(parsed.candidate.strength, 2);
    let mut unknown = entry;
    unknown["other"] = json!(1);
    assert!(TwinEntry::parse(unknown).is_err());
    let area = |name: &str| TwinArea {
        area_type: name.to_owned(),
        subtype: None,
    };
    let mut areas = [area(" Code "), area("b"), area("c")];
    check_twin_areas(&mut areas, "", "areas").unwrap();
    assert_eq!(areas[0].area_type, "code");
    assert!(
        check_twin_areas(
            &mut [area("a"), area("b"), area("c"), area("d")],
            "",
            "areas"
        )
        .is_err()
    );
}

#[test]
fn boundaries_reject_what_they_should() {
    assert!(ChatsArgs::parse(json!({ "operation": "list", "extra": 1 })).is_err());
    let args = ChatsArgs::parse(json!({ "operation": "start", "title": "  t  " })).unwrap();
    assert_eq!(args.title.as_deref(), Some("t"));
    for (at, ok) in [
        ("2026-01-02T10:00:00+02:00", true),
        ("2026-01-02T10:00Z", true),
        ("2026-01-02T10:00:00", false),
        ("2026-01-02T10:00:00+25:00", false),
    ] {
        assert_eq!(ScheduleSave::parse(json!({ "at": at })).is_ok(), ok, "{at}");
    }
}

#[test]
fn a_line_keeps_the_model_saved_as_one_name() {
    let model = |value: serde_json::Value| {
        let line =
            serde_json::json!({ "id": "lines", "name": "Lines", "createdAt": "", "model": value });
        serde_json::from_value::<fl_proto_services::lines::LinesLine>(line)
            .map(|line| serde_json::to_value(line.model).unwrap())
            .unwrap()
    };
    let split = serde_json::json!({ "provider": "fireworks", "model": "accounts/x/deepseek" });
    assert_eq!(model("fireworks/accounts/x/deepseek".into()), split);
    assert!(model("no-provider".into()).is_null());
}

#[test]
fn a_journal_row_held_for_a_reason_that_is_gone_still_loads() {
    for (held, expected) in [("check_in_limit", None), ("away", Some("away"))] {
        let row = serde_json::json!({ "delivered": false, "proactive": true, "held": held });
        let row: fl_proto_services::lines::LinesSayResult = serde_json::from_value(row).unwrap();
        assert_eq!(row.held.map(|held| held.as_str()), expected);
    }
}
