use std::fs;
use std::path::Path;

use fl_base::testing::temp_dir;
use fl_ports::{ExternalChange, ReadState, ReadTracker as _, ShownRange};
use fl_tool_util::{
    Encoding, ReadTracker, decode_file_bytes, detect_encoding,
    discover_scoped_instructions_for_file, display_path, encode_file_text, mutation_path,
    prepare_scratch, resolve_tool_path, windows_reserved_path_error,
};

fn run<T>(future: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(future)
}

#[test]
fn reserved_names_only_matter_on_windows() {
    for bad in ["NUL", "src/con.txt", "a\\com1.log", "dir/file ", "dir/a."] {
        assert!(windows_reserved_path_error(bad, true).is_some(), "{bad}");
    }
    for good in ["C:\\work\\src\\index.ts", "src/console.ts", ".env", "com10"] {
        assert_eq!(windows_reserved_path_error(good, true), None, "{good}");
    }
    assert_eq!(windows_reserved_path_error("NUL", false), None);
}

#[cfg(unix)]
#[test]
fn writes_stay_inside_the_workspace() {
    let root = temp_dir();
    let outside = temp_dir();
    std::os::unix::fs::symlink(&outside, root.join("way")).unwrap();
    fs::write(outside.join("secret"), "x").unwrap();
    std::os::unix::fs::symlink(outside.join("secret"), root.join("file")).unwrap();
    for input in ["way/new.txt", "way/deep/new.txt", "file"] {
        assert!(
            mutation_path(&root, input, Some("why"), &[]).is_err(),
            "{input}"
        );
    }
    assert!(mutation_path(&root, "../x", None, &[]).is_err());
    let path = mutation_path(&root, "a/b.txt", None, &[]).unwrap();
    assert_eq!(display_path(&root, &path), "a/b.txt");
    assert_eq!(display_path(&root, &root), ".");
}

#[test]
fn a_tilde_is_the_home_folder_with_either_slash() {
    let home = fl_base::paths::home_dir();
    let work = fl_base::testing::absolute("/work");
    let work = Path::new(&work);
    for (path, expected) in [
        ("~", home.clone()),
        ("~/docs/a.txt", home.join("docs/a.txt")),
        ("~\\docs\\a.txt", home.join("docs/a.txt")),
        ("~docs", work.join("~docs")),
    ] {
        assert_eq!(resolve_tool_path(work, path), expected, "{path}");
    }
}

#[test]
fn encodings_round_trip() {
    assert!(!detect_encoding(&[0xff, 0xfe, 65, 0]).binary);
    assert!(detect_encoding(&[0xff, 0xfa]).binary);
    assert!(detect_encoding(&[1; 100]).binary);
    assert!(!detect_encoding("Привет мир\n\t\x1b[32mok\x1b[0m\n".as_bytes()).binary);
    for bytes in [
        b"\xef\xbb\xbfhi\n".to_vec(),
        vec![0xff, 0xfe, b'h', 0, b'i', 0],
        vec![0xfe, 0xff, 0, b'h', 0, b'i'],
    ] {
        let file = decode_file_bytes(&bytes);
        assert_eq!(
            encode_file_text(&file.text, file.encoding, file.bom_bytes),
            bytes
        );
    }
    assert_eq!(encode_file_text("hi", Encoding::Utf8, 3), b"\xef\xbb\xbfhi");
}

#[test]
fn tells_an_outside_change_once() {
    let root = temp_dir();
    let file = root.join("a.txt");
    let path = file.to_str().unwrap();
    // A BOM stays part of the recorded text, so reading the same bytes again is no change.
    fs::write(&file, "\u{feff}one").unwrap();
    let reads = ReadTracker::new();
    reads.record(path, "\u{feff}one");
    assert!(run(reads.detect_external_changes(20)).is_empty());
    fs::write(&file, "\u{feff}two, longer").unwrap();
    let changes = run(reads.detect_external_changes(20));
    assert_eq!(changes[0].status, ExternalChange::Modified);
    assert!(run(reads.detect_external_changes(20)).is_empty());
    assert_eq!(reads.verify(path, "\u{feff}one"), ReadState::Current);
    assert_eq!(reads.verify(path, "other"), ReadState::Changed);
    assert_eq!(reads.verify("elsewhere", ""), ReadState::Unread);
    fs::remove_file(&file).unwrap();
    let changes = run(reads.detect_external_changes(20));
    assert_eq!(changes[0].status, ExternalChange::Deleted);
}

#[test]
fn a_partial_change_leaves_the_rest_of_the_file_unknown() {
    let root = temp_dir();
    let file = root.join("a.txt");
    let path = file.to_str().unwrap();
    let reads = ReadTracker::new();
    reads.record_change(path, "one", "two");
    assert_eq!(reads.verify(path, "two"), ReadState::Unread);
    reads.record(path, "one");
    reads.record_change(path, "one", "two");
    assert_eq!(reads.verify(path, "two"), ReadState::Current);

    fs::write(&file, "outside, two").unwrap();
    assert_eq!(run(reads.detect_external_changes(20)).len(), 1);
    fs::write(&file, "outside, three").unwrap();
    reads.record_change(path, "outside, two", "outside, three");
    assert_eq!(reads.verify(path, "outside, three"), ReadState::Changed);
    // The change of the model itself is not reported as one from outside.
    assert!(run(reads.detect_external_changes(20)).is_empty());
}

#[test]
fn shown_parts_are_forgotten_when_the_file_changes() {
    let reads = ReadTracker::new();
    let at = ShownRange {
        path: "/x/a",
        start: 1,
        end: 5,
    };
    reads.record("/x/a", "v1");
    assert!(!reads.mark_symbol_shown(at, "body"));
    assert!(reads.mark_symbol_shown(at, "body"));
    reads.mark_range_shown(at, "v1");
    assert!(reads.was_range_shown(at, "v1"));
    reads.record("/x/a", "v2");
    assert!(!reads.was_range_shown(at, "v1"));
    assert!(!reads.mark_symbol_shown(at, "body"));
    reads.record("/x/b", "b");
    reads.record("/x/a", "v2");
    assert_eq!(reads.recent_paths(5), ["/x/a", "/x/b"]);
    assert!(reads.mark_instruction_seen("/x/AGENTS.md"));
    assert!(!reads.mark_instruction_seen("/x/AGENTS.md"));
    // A compacted history no longer holds them, so the next read shows them again.
    reads.clear_shown();
    assert!(reads.mark_instruction_seen("/x/AGENTS.md"));
    reads.record("/x/opened.rs", "a");
    reads.record_glimpsed("/x/matched.rs", "b");
    assert!(reads.was_read("/x/matched.rs"));
    let recent = reads.recent_paths(8);
    assert_eq!(recent.first().map(String::as_str), Some("/x/opened.rs"));
    assert!(!recent.iter().any(|path| path == "/x/matched.rs"));
}

#[test]
fn finds_instructions_of_folders_and_rules() {
    let root = temp_dir();
    fs::create_dir_all(root.join("a/b")).unwrap();
    fs::create_dir_all(root.join(".claude/rules")).unwrap();
    fs::write(root.join("AGENTS.md"), "root").unwrap();
    fs::write(root.join("a/AGENTS.md"), "outer").unwrap();
    fs::write(root.join("a/b/CLAUDE.md"), "x".repeat(20_000)).unwrap();
    fs::write(
        root.join(".claude/rules/ts.md"),
        "---\npaths: [\"**/*.ts\"]\n---\nrule",
    )
    .unwrap();
    fs::write(
        root.join(".claude/rules/top.md"),
        "---\npaths: \"*.ts\"\n---\nno",
    )
    .unwrap();
    let found =
        discover_scoped_instructions_for_file(&root, Path::new(&root.join("a/b/c.ts")), &|_| true);
    let paths: Vec<_> = found.iter().map(|notice| notice.path.as_str()).collect();
    assert_eq!(
        paths,
        ["a/AGENTS.md", "a/b/CLAUDE.md", ".claude/rules/ts.md"]
    );
    assert!(
        found[1]
            .text
            .contains("[Truncated at 16384 bytes; use read on ")
    );
    assert_eq!(found[2].text, "rule");
}

#[cfg(unix)]
#[test]
fn scratch_is_never_a_link() {
    let root = temp_dir();
    let path = root.join("scratch/one");
    prepare_scratch(Some(&path)).unwrap();
    prepare_scratch(Some(&path)).unwrap();
    std::os::unix::fs::symlink(&root, root.join("link")).unwrap();
    assert!(prepare_scratch(Some(&root.join("link"))).is_err());
}
