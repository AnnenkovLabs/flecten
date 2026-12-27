use std::path::Path;

use fl_events::Event;
use fl_proto_services::review::{
    BuiltinLensId, ReviewLens, ReviewMode, ReviewModel, ReviewSeverity,
};
use fl_proto_services::review_run::ReviewVerification;
use fl_review::rules::*;
use serde_json::json;

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

fn covers(pattern: &str, path: &str) -> bool {
    !select_paths(&strings(&[pattern]), &strings(&[path])).is_empty()
}

#[test]
fn patterns_cover_files_folders_and_globs() {
    for (pattern, path) in [
        ("src", "src/a/b.rs"),
        ("./src/*.rs", "src/a.rs"),
        ("src/**/mod.rs", "src/a/b/mod.rs"),
        ("src/a*c.ts", "src/abbc.ts"),
        ("**", "x"),
    ] {
        assert!(covers(pattern, path), "{pattern} {path}");
    }
    for (pattern, path) in [
        ("src/*.rs", "src/a/b.rs"),
        ("Src", "src/a"),
        ("a*a", "a"),
        ("", "a"),
    ] {
        assert!(!covers(pattern, path), "{pattern} {path}");
    }
    let files = strings(&["a/x", "b/y"]);
    assert_eq!(select_paths(&strings(&["b\\"]), &files), strings(&["b/y"]));
}

#[test]
fn a_diff_gives_paths_and_changed_lines() {
    let diff = "diff --git a/old b/new\nsimilarity index 90%\nrename from old\nrename to new\n\
--- a/old\n+++ b/new\n@@ -1,3 +1,3 @@\n a\n-b\n+B\n c\n\
diff --git a/gone b/gone\ndeleted file mode 100644\n--- a/gone\n+++ /dev/null\n@@ -1 +0,0 @@\n-x\n";
    let files = parse_unified_diff(diff);
    assert_eq!(files.len(), 2);
    let renamed = &files[0].0;
    assert_eq!(
        (renamed.path.as_str(), renamed.old_path.as_deref()),
        ("new", Some("old"))
    );
    assert_eq!(renamed.changed, Some(vec![(2, 2)]));
    assert_eq!((renamed.additions, renamed.deletions), (1, 1));
    assert_eq!(files[1].0.status, DiffStatus::Deleted);
    assert_eq!(files[1].0.path, "gone");
}

#[test]
fn release_tags_and_revision_names() {
    for tag in ["v1.2.3", "release-2.0", "pkg@1.4", "a/version_1"] {
        assert_eq!(is_release_tag(tag), tag != "a/version_1", "{tag}");
    }
    assert!(!is_release_tag("v1.0.0-rc1"));
    assert!(safe_ref("main~2"));
    assert!(!safe_ref("--output=x") && !safe_ref("a b") && !safe_ref(""));
}

fn candidate(title: &str, file: &str, line: f64, evidence: &str) -> Candidate {
    Candidate {
        title: title.to_owned(),
        severity: ReviewSeverity::High,
        confidence: 0.75,
        file: file.to_owned(),
        start_line: line,
        end_line: None,
        evidence: evidence.to_owned(),
        body: "the loop reads past the end of the buffer".to_owned(),
        suggestion: None,
        pre_existing: false,
        lens: String::new(),
        reviewer: "r1".to_owned(),
        model: "a/b".to_owned(),
    }
}

#[test]
fn a_quote_is_found_again_and_a_missing_one_lowers_confidence() {
    let lines = strings(&["fn a() {", "  let  x = buffer[len];", "}"]);
    let changed = [(2, 2)];
    let file = CheckedFile {
        lines: Some(&lines),
        changed: Some(&changed),
        outside_change: false,
        old: &[],
    };
    let found = check_candidate(
        "f1".to_owned(),
        &candidate("t", "./x.rs", 99.0, "let x = buffer[len];"),
        &file,
    )
    .unwrap();
    assert_eq!(
        (found.start_line, found.confidence, found.anchored),
        (2, 75.0, true)
    );
    assert!(found.in_change && !found.pre_existing);
    let outside = CheckedFile {
        lines: Some(&lines),
        changed: None,
        outside_change: true,
        old: &[],
    };
    let lost = check_candidate(
        "f2".to_owned(),
        &candidate("t", "x", 1.0, "not there"),
        &outside,
    )
    .unwrap();
    assert_eq!((lost.confidence, lost.anchored), (50.0, false));
    assert!(!lost.in_change && lost.pre_existing);
    let gone = CheckedFile::default();
    assert_eq!(
        check_candidate("f3".to_owned(), &candidate("t", "x", 1.0, ""), &gone),
        Err(Dropped::NoFile)
    );
    assert_eq!(snap_confidence(62.5), 50.0);
}

#[test]
fn the_same_defect_merges_and_a_refuted_one_stays_apart() {
    let lines = strings(&["let x = buffer[len];"]);
    let file = CheckedFile {
        lines: Some(&lines),
        ..CheckedFile::default()
    };
    let make = |id: &str, reviewer: &str| {
        let mut raw = candidate("Out of bounds read", "x.rs", 1.0, "let x = buffer[len];");
        raw.reviewer = reviewer.to_owned();
        check_candidate(id.to_owned(), &raw, &file).unwrap()
    };
    let merged = merge_findings(&[make("f1", "r1"), make("f2", "r2")]);
    assert_eq!((merged.len(), merged[0].sources.len()), (1, 2));
    let mut refuted = make("f2", "r2");
    refuted.verification = ReviewVerification::Refuted;
    assert_eq!(merge_findings(&[make("f1", "r1"), refuted]).len(), 2);
    let mut orphan = make("f3", "r3");
    orphan.verification = ReviewVerification::Duplicate;
    assert_eq!(
        merge_findings(&[orphan])[0].verification,
        ReviewVerification::Unresolved
    );
}

#[test]
fn a_swarm_adds_a_challenger_and_verifiers_avoid_the_raiser() {
    let models = [
        ReviewModel {
            provider: "a".to_owned(),
            model: "b".to_owned(),
        },
        ReviewModel {
            provider: "c".to_owned(),
            model: "d".to_owned(),
        },
    ];
    let lenses = [ReviewLens::Builtin {
        id: BuiltinLensId::Correctness,
    }];
    let files: Vec<ScopeFile> = parse_unified_diff(
        &(0..13)
            .map(|n| format!("diff --git a/f{n} b/f{n}\n"))
            .collect::<String>(),
    )
    .into_iter()
    .map(|(file, _)| file)
    .collect();
    let plans = plan_reviewers(ReviewMode::Swarm, &lenses, &models, &files);
    assert_eq!(plans.len(), 6);
    assert_eq!(plans.last().map(|p| (p.shard, p.shards)), Some((1, 2)));
    assert_eq!(shard_files(&[], 3).len(), 1);
    let lines = strings(&["x"]);
    let file = CheckedFile {
        lines: Some(&lines),
        ..CheckedFile::default()
    };
    let finding = check_candidate("f1".to_owned(), &candidate("t", "x", 1.0, ""), &file).unwrap();
    let (verifiers, left) = plan_verifiers(&[finding], &models);
    assert_eq!(verifiers[0].model.provider, "c");
    assert!(left.is_empty());
}

#[test]
fn session_facts_read_prompts_and_written_files() {
    let event = |value: serde_json::Value| Event::parse(value).unwrap();
    let tool = |name: &str, ok: bool, args: serde_json::Value| {
        json!({"type": "tool.finished", "sessionId": "s",
            "call": {"id": "1", "name": name, "args": args},
            "result": {"ok": ok, "output": ""}})
    };
    let events = [
        event(
            json!({"type": "session.started", "sessionId": "s", "provider": "p",
            "model": "m", "prompt": " fix it "}),
        ),
        event(tool("write", true, json!({"path": "/w/src/a.rs"}))),
        event(tool("write", false, json!({"path": "b.rs"}))),
        event(tool(
            "apply_patch",
            true,
            json!({"patch": "*** Add File: c.rs\n+x"}),
        )),
        event(tool("write", true, json!({"path": "../up"}))),
    ];
    let facts = fl_review::rules::session_facts(Path::new("/w"), &events);
    assert_eq!(facts.prompts, strings(&["fix it"]));
    assert_eq!(facts.files, strings(&["src/a.rs", "c.rs"]));
}

#[test]
fn reports_and_python_commands() {
    let parsed: serde_json::Value = parse_report("Here:\n```json\n{\"a\": 1}\n```").unwrap();
    assert_eq!(parsed["a"], 1);
    assert!(parse_report::<serde_json::Value>("no object").is_none());
    let which = |name: &str| {
        Some(
            match name {
                "python3" => "C:\\Users\\x\\AppData\\Local\\Microsoft\\WindowsApps\\python3.exe",
                "python" => "C:\\Python\\python.exe",
                _ => "py",
            }
            .to_owned(),
        )
    };
    assert_eq!(
        resolve_python_command("python3", true, &which),
        ["C:\\Python\\python.exe"]
    );
    assert_eq!(resolve_python_command("py311", true, &which), ["py311"]);
    assert_eq!(
        resolve_python_command("python3", false, &which),
        ["python3"]
    );
}
