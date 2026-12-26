use fl_tool_util::{
    HashEditOp, HashOp, apply_hash_edits, format_hashline, hash_line, parse_hash_ref,
    strip_hashline_prefix,
};

fn at(body: &str, line: usize) -> String {
    let text = body.lines().nth(line - 1).unwrap_or("");
    format!("{line}:{}", hash_line(text))
}

fn op(op: HashOp, start: String, end: Option<String>, content: &str) -> HashEditOp {
    HashEditOp {
        op,
        start,
        end,
        content: Some(content.to_owned()),
    }
}

fn apply(body: &str, edits: &[HashEditOp]) -> String {
    apply_hash_edits(body, edits).unwrap().body
}

#[test]
fn hashes_match_the_published_format() {
    // Values of the hashes a journal of an older session holds.
    assert_eq!(hash_line(""), "c5");
    assert_eq!(format_hashline(3, "abc"), "3:bf|abc");
    assert_eq!(hash_line("const a = 1;"), "8c");
    assert_eq!(hash_line("Привет 😀"), "a4");
}

#[test]
fn parses_references_and_copied_prefixes() {
    for reference in ["12:a3", "12#A3", " 12:a3|const x = 1;"] {
        let parsed = parse_hash_ref(reference).unwrap();
        assert_eq!((parsed.line, parsed.hash.as_str()), (12, "a3"));
    }
    for reference in ["x:a3", "12:zz", "0:a3", "12:a3x"] {
        assert_eq!(parse_hash_ref(reference), None);
    }
    assert_eq!(strip_hashline_prefix("5:ab|text"), "text");
    assert_eq!(strip_hashline_prefix("5#ab:text"), "text");
    assert_eq!(strip_hashline_prefix("5:ab:text"), "5:ab:text");
    assert_eq!(strip_hashline_prefix("plain line"), "plain line");
}

#[test]
fn applies_edits_bottom_up_and_keeps_endings() {
    let body = "a\nb\nc\n";
    assert_eq!(
        apply(body, &[op(HashOp::Replace, at(body, 2), None, "B")]),
        "a\nB\nc\n"
    );
    let delete = op(HashOp::Delete, at(body, 1), Some(at(body, 2)), "");
    assert_eq!(apply(body, &[delete]), "c\n");
    let two = [
        op(HashOp::Replace, at(body, 1), None, "A"),
        op(HashOp::InsertAfter, at(body, 3), None, "d"),
    ];
    assert_eq!(apply(body, &two), "A\nb\nc\nd\n");
    let open = "a\nb\nc";
    let insert = op(HashOp::InsertAfter, at(open, 3), None, "d");
    assert_eq!(apply(open, &[insert]), "a\nb\nc\nd");
    let crlf = "a\r\nb\r\n";
    let replace = op(HashOp::Replace, at(crlf, 1), None, "x\r\ny\n");
    assert_eq!(apply(crlf, &[replace]), "x\r\ny\r\nb\r\n");
}

#[test]
fn one_stale_or_overlapping_edit_rejects_the_batch() {
    let body = "a\nb\nc\n";
    let stale = [
        op(HashOp::Replace, at(body, 1), None, "A"),
        op(HashOp::Replace, "2:00".to_owned(), None, "B"),
    ];
    let error = apply_hash_edits(body, &stale).unwrap_err();
    assert!(error.starts_with("No changes applied.\nEdit 2: start 2:00 is stale"));
    assert!(error.ends_with(&format_hashline(2, "b")));
    let overlap = [
        op(HashOp::Replace, at(body, 1), Some(at(body, 2)), "x"),
        op(HashOp::Replace, at(body, 2), None, "y"),
    ];
    assert!(
        apply_hash_edits(body, &overlap)
            .unwrap_err()
            .contains("overlaps edit 1")
    );
}
