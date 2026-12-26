use fl_text::diff_text;
use serde_json::json;

#[test]
fn equal_and_crlf_texts_have_no_changes() {
    assert_eq!(diff_text("a\nb\n", "a\nb\n").hunks.len(), 0);
    let crlf = diff_text("a\r\nb\r\n", "a\nb\n");
    assert_eq!((crlf.add, crlf.del, crlf.hunks.len()), (0, 0, 0));
}

#[test]
fn numbers_lines_and_serializes_for_the_ui() {
    let got = serde_json::to_value(diff_text("one\ntwo\n", "one\nthree\n")).unwrap();
    assert_eq!(
        got,
        json!({"add": 1, "del": 1, "hunks": [{"header": "@@ -1,2 +1,2 @@", "lines": [
            {"kind": "ctx", "oldLine": 1, "newLine": 1, "text": "one"},
            {"kind": "del", "oldLine": 2, "newLine": null, "text": "two"},
            {"kind": "add", "oldLine": null, "newLine": 2, "text": "three"},
        ]}]})
    );
}

#[test]
fn oversized_pairs_keep_counts_only() {
    let big = "x\n".repeat(2001);
    let other = "y\n".repeat(2001);
    let got = diff_text(&big, &other);
    assert_eq!((got.add, got.del, got.hunks.len()), (2001, 2001, 0));
}
