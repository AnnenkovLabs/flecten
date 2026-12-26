use fl_text::*;

#[test]
fn folds_passing_runs_and_blank_runs() {
    let short = "✓ 1\n✓ 2\n✓ 3\n✓ 4\n✓ 5";
    assert_eq!(fold_command_output(short, false), short);
    assert_eq!(
        fold_command_output(short, true),
        "... [5 passing test lines omitted] ..."
    );
    assert_eq!(
        fold_command_output("a\n\n\n\n\nb\n\n\nc", false),
        "a\n\nb\n\n\nc"
    );
    assert!(is_error_signal_line(
        "src/a.ts:1:2 - error TS2322: bad type"
    ));
    assert!(!is_error_signal_line("✓ handles TypeError cleanly"));
    assert!(!is_passing_test_line("ok foo FAIL"));
}

#[test]
fn excerpt_keeps_ends_and_errors_within_both_limits() {
    let lines: Vec<String> = (0..4000)
        .map(|i| {
            if i % 10 == 0 {
                format!("ERROR {i}")
            } else {
                format!("line {i}")
            }
        })
        .collect();
    let got = smart_excerpt_command_output(&lines.join("\n"), 100_000, 1000);
    assert!(got.truncated);
    assert!(got.text.split('\n').count() <= 1000);
    assert!(got.text.starts_with("ERROR 0\n") && got.text.ends_with("line 3999"));
    assert!(got.text.contains("ERROR 300") && got.text.contains("lines omitted"));
    let tiny = smart_excerpt_command_output(&"é".repeat(100), 51, 10);
    assert_eq!(tiny.text, "é".repeat(25));
}

#[test]
fn clips_and_markdown_cannot_be_escaped() {
    let cut = truncate_middle(&"😀".repeat(100), 120);
    assert_eq!(cut.removed, 180);
    assert!(cut.text.contains("[... 180 chars omitted ...]"));
    assert_eq!(markdown_value("`a`\nb"), "`` `a` b ``");
    assert_eq!(markdown_code("```", "text"), "````text\n```\n````");
    assert_eq!(
        markdown_data("T", &[("n", Some("x".into())), ("u", None)], "y"),
        "## T\n\n- n: `x`\n\n```text\ny\n```"
    );
    assert_eq!(markdown_excerpt("T", &[], &"z".repeat(500), 10), "");
}

#[test]
fn lines_of_every_test_runner_are_known() {
    for line in [
        "✓ renders button",
        "✔ all checks",
        "PASS tests/a.test.ts",
        "ok 1 - works",
        "[PASS] case 1",
        "(pass) test one [1ms]",
        "test parse_ok ... ok",
        "passed 4 tests",
    ] {
        assert!(is_passing_test_line(line), "{line}");
    }
    for line in [
        "FAIL src/a.test.ts",
        "FAILED tests/test_mod.py::test_x",
        "ERROR: build failed",
        "Error: boom",
        "AssertionError: expected 1 to equal 2",
        "Traceback (most recent call last):",
        "panic: runtime error",
        "error[E0308]: mismatched types",
        "✖ failed test",
        "✗ failed test",
        "NullPointerException: null",
        "SyntaxError: Unexpected token",
        "TypeError: undefined is not a function",
        "ReferenceError: x is not defined",
        "FATAL: crash",
        "fatal: not a git repository",
    ] {
        assert!(is_error_signal_line(line), "{line}");
    }
}

#[test]
fn only_long_runs_of_passes_are_folded() {
    let long: Vec<String> = (0..85).map(|n| format!("✓ test {n}")).collect();
    assert_eq!(
        fold_command_output(&long.join("\n"), false),
        "... [85 passing test lines omitted] ..."
    );
    assert_eq!(
        fold_command_output("✓ 1\n✓ 2\n✓ 3\n✓ 4\nFAIL broken\n✓ 5\n✓ 6\n✓ 7", true),
        "... [4 passing test lines omitted] ...\nFAIL broken\n✓ 5\n✓ 6\n✓ 7"
    );
}

#[test]
fn an_error_in_the_middle_keeps_the_lines_around_it() {
    let mut lines: Vec<String> = (0..400)
        .map(|n| format!("log line {n}: {}", "a".repeat(60)))
        .collect();
    let error = "before 1\nbefore 2\nbefore 3\nsrc/main.ts:150:1 - error TS2345: Argument mismatch\nafter 1\nafter 2\nafter 3";
    lines[150] = error.to_owned();
    let got = smart_excerpt_command_output(&lines.join("\n"), 4000, 80);
    assert!(got.truncated && got.text.len() <= 4000);
    assert!(got.text.split('\n').count() <= 80);
    for part in ["log line 0:", error, "log line 399:", "lines omitted"] {
        assert!(got.text.contains(part), "{part}: {}", got.text);
    }
}
