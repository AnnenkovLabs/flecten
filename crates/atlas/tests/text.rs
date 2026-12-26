use fl_atlas::lines::{identifier, plain_text};
use fl_atlas::yaml;
use serde_json::json;

#[test]
fn yaml_scalars_are_quoted_only_where_a_reader_would_change_them() {
    for plain in [
        "a b",
        "a:b",
        "2026-12-19T10:00:00.000Z",
        "Привет",
        "a\\b",
        "1.2.3",
        "..",
        "=",
    ] {
        assert_eq!(yaml::flow(&json!(plain)), plain, "{plain}");
    }
    for quoted in [
        "", "true", "y", "null", "~", "123", "1.5", "0x1F", "1-2", "- a", "a: b", "a #b", "a,b",
        "a:", " a", "it's", "---a", ".",
    ] {
        assert!(yaml::flow(&json!(quoted)).starts_with('"'), "{quoted}");
    }
    assert_eq!(yaml::flow(&json!("a\n\u{1}")), "\"a\\n\\x01\"");
    let nested = json!({"e": [], "m": [{"a": 1, "d": {}}], "a": ["x", "y"]});
    assert_eq!(
        yaml::block(&nested),
        "e: \n  []\nm: \n  - a: 1\n    d: \n      {}\na: \n  - x\n  - \"y\""
    );
    let read: serde_json::Value = serde_norway::from_str(&yaml::block(&nested)).unwrap();
    assert_eq!(read, nested);
}

#[test]
fn plain_text_drops_marks_and_keeps_the_layout() {
    for (source, expected) in [
        ("a\n\nb", "a\n\n\nb"),
        ("# H\ntext", "H\ntext"),
        ("- one\n- **two**\n\nafter", "one\ntwo\n\n\nafter"),
        ("1. a\n\n2. b", "a\n\nb"),
        ("```js\nx=1\ny\n```\nnext", "x=1\ny\nnext"),
        ("[t](u) ![alt](i.png) `c` ~~d~~", "t alt c d"),
        ("- [ ] task\n- [x] done", "[ ] task\n[x] done"),
        ("| a |\n|---|\n| 1 |\n\nz", "| a |\n|---|\n| 1 |\n\nz"),
    ] {
        assert_eq!(plain_text(source), expected, "{source:?}");
    }
}

#[test]
fn identifiers_are_short_readable_and_unique() {
    assert_eq!(identifier("Fix Auth: café!", &[], 40), "fix-auth-cafe");
    assert_eq!(identifier("Привет", &["line"], 40), "line-2");
    assert_eq!(identifier("abc def", &["abc"], 4), "ab-2");
}
