use fl_base::hash::{Fnv1a, new_id, sha256_hex, stable_id};
use fl_base::markdown::{markdown_code, markdown_data, markdown_excerpt, markdown_value};
use fl_base::strings::{self, Utf8Decoder, locale_compare};
use fl_base::truncate::{format_size, truncate_head, truncate_lines, truncate_middle};
use fl_base::{time, utf16};

#[test]
fn utf16_positions_never_split_a_character() {
    let text = "aж😀b";
    assert_eq!(utf16::len(text), 5);
    assert_eq!(
        (
            utf16::head(text, 3),
            utf16::head(text, 4),
            utf16::head(text, 9)
        ),
        ("aж", "aж😀", text)
    );
    assert_eq!(
        (
            utf16::tail(text, 2),
            utf16::tail(text, 3),
            utf16::tail(text, 0)
        ),
        ("b", "😀b", "")
    );
    assert_eq!(
        (utf16::slice(text, 1, 4), utf16::slice(text, 3, 2)),
        ("ж😀", "")
    );
    assert_eq!(
        (utf16::byte_index(text, 2), utf16::units_before(text, 7)),
        (3, 4)
    );
}

#[test]
fn names_sort_like_in_the_interface() {
    let sorted = [
        "_x", "-x", ".x", "1", "10", "2", "a b", "a_b", "a-b", "a.b", "a/b", "ab", "aB", "Ab",
        "AB", "ae", "æ", "af", "e", "E", "é", "É", "resume", "Resume", "résumé", "Strasse",
        "Straße", "z", "ω", "а", "е", "ё", "ж", "и", "й", "я",
    ];
    for (index, left) in sorted.iter().enumerate() {
        for (other, right) in sorted.iter().enumerate() {
            assert_eq!(
                locale_compare(left, right),
                index.cmp(&other),
                "{left} {right}"
            );
        }
    }
    assert!(locale_compare("e\u{301}a", "eb").is_lt());
}

#[test]
fn small_text_helpers() {
    assert_eq!(strings::dash_slug("  My Provider (EU) "), "my-provider-eu");
    assert_eq!(strings::encode_uri_component("a/b c*é"), "a%2Fb%20c*%C3%A9");
    assert_eq!(strings::alphanumeric_lower("GPT-4.1 mini"), "gpt41mini");
    assert_eq!(strings::one_line(" a\n\tb\u{a0}\u{feff}c "), "a b c");
    assert!(
        strings::is_ipv4("127.0.0.1") && !strings::is_ipv4("1.2.3") && !strings::is_ipv4("a.1.1.1")
    );
    assert_eq!(strings::shared_limit(&[10, 100, 200], 130), Some(60));
    assert_eq!(strings::shared_limit(&[10, 20], 30), None);
    assert_eq!(
        strings::fill("{{a}} {{ b }} {{c}} {{a", &[("a", "{{b}}"), ("b", "2")]),
        "{{b}} 2 {{c}} {{a"
    );
}

#[test]
fn a_decoder_joins_characters_that_were_split() {
    let bytes = "a😀ж".as_bytes();
    for size in 1..5 {
        let mut decoder = Utf8Decoder::new();
        let mut text: String = bytes
            .chunks(size)
            .map(|chunk| decoder.push(chunk))
            .collect();
        text.push_str(&decoder.finish());
        assert_eq!(text, "a😀ж");
    }
    let mut decoder = Utf8Decoder::new();
    assert_eq!(decoder.push(b"a\xff\xf0\x9f"), "a\u{fffd}");
    assert_eq!(decoder.finish(), "\u{fffd}");
}

#[test]
fn a_decoder_can_leave_out_the_mark_at_the_start() {
    let mut decoder = Utf8Decoder::without_mark();
    assert_eq!(decoder.push(b"\xef\xbb"), "");
    assert_eq!(
        decoder.push("\u{feff}a\u{feff}".as_bytes().split_at(2).1),
        "a\u{feff}"
    );
    assert_eq!(decoder.push("\u{feff}".as_bytes()), "\u{feff}");
    assert_eq!(Utf8Decoder::new().push("\u{feff}a".as_bytes()), "\u{feff}a");
}

#[test]
fn cuts_say_what_is_missing() {
    let cut = truncate_middle(&"ж".repeat(100), 120);
    let end = "ж".repeat(10);
    assert_eq!(
        cut.text,
        format!("{end}\n\n[... 80 chars omitted ...]\n\n{end}")
    );
    assert_eq!((cut.truncated, cut.removed), (true, 80));

    let cut = truncate_lines("1\n2\n3\n4\n5", 2);
    assert_eq!(cut.text, "1\n\n[... 3 lines omitted ...]\n\n5");
    assert_eq!((cut.total_lines, cut.output_lines), (5, 2));
    assert!(!truncate_lines("1\n2", 1).truncated);

    let cut = truncate_head("one\ntwo\nthree", 5, 8);
    assert_eq!(
        (cut.text.as_str(), cut.output_lines, cut.total_lines),
        ("one\ntwo", 2, 3)
    );
    let sizes = [0, 1023, 1536, 1024 * 1024 - 1, 5 * 1024 * 1024 / 2].map(format_size);
    assert_eq!(sizes, ["0B", "1023B", "1.5KB", "1024.0KB", "2.5MB"]);
}

#[test]
fn data_cannot_leave_its_markdown() {
    assert_eq!(markdown_value("a\nb"), "`a b`");
    assert_eq!(markdown_value("`x``"), "``` `x`` ```");
    assert_eq!(
        markdown_code("a\n```\nb", "text"),
        "````text\na\n```\nb\n````"
    );
    let fields = [("path", Some("a.rs".to_owned())), ("line", None)];
    let whole = "## File\n\n- path: `a.rs`\n\n```text\nbody\n```";
    assert_eq!(markdown_data("File", &fields, "body"), whole);
    let text = "word ".repeat(400);
    let excerpt = markdown_excerpt("File", &fields, &text, 500);
    assert!(excerpt.len() <= 500 && excerpt.contains("chars omitted"));
    assert_eq!(markdown_excerpt("File", &fields, &text, 20), "");
}

#[test]
fn timestamps_have_one_form() {
    assert_eq!(time::iso(1_797_642_268_005), "2026-12-19T01:04:28.005Z");
    assert_eq!(time::iso(-1), "1969-12-31T23:59:59.999Z");
    assert_eq!(
        time::parse_iso("2026-12-19T01:04:28.005Z"),
        Some(1_797_642_268_005)
    );
    assert_eq!(
        time::parse_iso("2026-12-19T03:04:28+02:00"),
        Some(1_797_642_268_000)
    );
    assert_eq!(time::parse_iso("1970-01-02"), Some(86_400_000));
    assert_eq!(time::parse_iso("soon"), None);
    assert!(
        time::is_utc_datetime("2026-12-19T01:04:28Z")
            && time::is_utc_datetime("2026-12-19T01:04:28.1Z")
    );
    for text in [
        "2026-12-19T01:04Z",
        "2026-02-30T01:04:28Z",
        "2026-12-19T01:04:28+00:00",
        "2026-12-19T23:59:60Z",
        "2026-12-19T01:04:28.Z",
    ] {
        assert!(!time::is_utc_datetime(text), "{text}");
    }
}

#[test]
fn durations_name_two_neighbouring_units() {
    let day = 86_400_000;
    let cases = [
        (0, "0 seconds"),
        (999, "0 seconds"),
        (61_000, "1 minute 1 second"),
        (3 * day + 5000, "3 days"),
        (3 * day + 4 * 3_600_000 + 60_000, "3 days 4 hours"),
    ];
    for (ms, text) in cases {
        assert_eq!(time::duration_text(ms), text);
    }
}

#[test]
fn hashes_and_ids() {
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(stable_id("abc", 8), "ba7816bf");
    assert_eq!(Fnv1a::new().hex(), "cbf29ce484222325");
    let mut hash = Fnv1a::new();
    hash.text("a");
    assert_eq!(hash.hex(), "af63dc4c8601ec8c");
    let id = new_id("run");
    let uuid = id.strip_prefix("run_").unwrap();
    assert!(
        uuid.len() == 36 && uuid.as_bytes()[14] == b'4' && b"89ab".contains(&uuid.as_bytes()[19])
    );
    assert_ne!(id, new_id("run"));
}
