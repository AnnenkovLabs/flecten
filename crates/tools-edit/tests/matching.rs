use fl_tools_edit::{
    MatchStrategy as S, apply_hunks, find_edit_matches, mismatch_hint, parse_apply_patch,
};

fn find(body: &str, old: &str, all: bool) -> (S, usize) {
    let found = find_edit_matches(body, old, "REPLACED", all);
    (found.strategy, found.matches.len())
}

#[test]
fn each_stage_of_the_cascade_is_reached() {
    let cases = [
        ("a();\r\nb();\r\n", "a();\nb();", S::Exact, 1),
        ("say(1);  \nnext\n", "say(1);\nnext", S::TrimEnd, 1),
        (
            "    if (x) {\n        run();\n    }\n",
            "  if (x) {\n      run();\n  }",
            S::Indent,
            1,
        ),
        (
            "say \u{201c}hello\u{201d} é x\n",
            "say \"hello\" é x",
            S::Unicode,
            1,
        ),
        ("  return  a +  b;\n", "return a + b;", S::Whitespace, 1),
        ("line one\nline two\n", "line one\\nline two", S::Escape, 1),
        (
            "x\nfoo();\nbar();\ny\n",
            "\n\nfoo();\nbar();\n\n",
            S::TrimmedBoundary,
            1,
        ),
        (
            "function f() {\n  const a = 2;\n  return a;\n}\n",
            "function f() {\n  const a = 1;\n  return a;\n}",
            S::ContextAware,
            1,
        ),
        (
            "if (x) {\n  doThing(alphaBeta);\n}\n",
            "if (x) {\n  doThing(alpha);\n}",
            S::BlockAnchor,
            1,
        ),
        (
            "if (x) {\n  y();\n}\n",
            "if (x) {\n  totally different stuff here\n}",
            S::Exact,
            0,
        ),
    ];
    for (body, old, strategy, count) in cases {
        assert_eq!(find(body, old, false), (strategy, count), "{old:?}");
    }
    assert_eq!(find("a  b\nx\na   b\n", "a b", true), (S::Whitespace, 2));
}

#[test]
fn a_block_found_by_its_ends_drops_no_line_and_picks_no_favourite() {
    let longer =
        "if (ready) {\n  stepOne();\n  stepTwo();\n  stepThree();\n  criticalStepFour();\n}\n";
    assert_eq!(find(longer, "if (ready) {\n  stepOne();\n}", false).1, 0);
    let twice = "if (flag) {\n  runWorkerAlpha();\n}\nif (flag) {\n  runWorkerAlphas();\n}\n";
    assert_eq!(
        find(twice, "if (flag) {\n  runWorkerAlph();\n}", false).1,
        2
    );
}

#[test]
fn over_escaped_text_is_written_unescaped_and_each_line_keeps_its_ending() {
    let found = find_edit_matches("foo\nbar\n", "foo\\nbar", "foo\\nbaz", false);
    assert_eq!(found.new_string, "foo\nbaz");
    let hunk = fl_tools_edit::Hunk {
        lines: vec![
            line(fl_tools_edit::HunkLineKind::Delete, "b"),
            line(fl_tools_edit::HunkLineKind::Add, "B"),
        ],
        ..Default::default()
    };
    assert_eq!(
        apply_hunks("f", "a\r\nb\nc\n", &[hunk]).as_deref(),
        Ok("a\r\nB\nc\n")
    );
}

fn line(kind: fl_tools_edit::HunkLineKind, text: &str) -> fl_tools_edit::HunkLine {
    fl_tools_edit::HunkLine {
        kind,
        text: text.into(),
    }
}

#[test]
fn unicode_matches_are_ranges_of_the_real_text() {
    let body = "é \u{2014} x, é \u{2014} x";
    let found = find_edit_matches(body, "é - x", "y", true);
    let texts: Vec<_> = found
        .matches
        .iter()
        .map(|m| &body[m.start..m.end])
        .collect();
    assert_eq!(texts, ["é \u{2014} x", "é \u{2014} x"]);
}

#[test]
fn the_hint_names_an_applied_edit_or_the_closest_place() {
    let body = "function compute(a: number) {\n  const doubled = a * 2;\n  return doubled + 1;\n}";
    let new = "  const doubled = a * 2;\n  return doubled + 1;";
    assert!(mismatch_hint(body, "const old = 0;", Some(new)).contains("already present"));
    let near = mismatch_hint(
        body,
        "  const doubled = a * 2;\n  return doubled + 999;",
        None,
    );
    assert!(
        near.contains("around line 2") && near.contains("2:   const doubled"),
        "{near}"
    );
    assert!(mismatch_hint(body, "2:   const doubled = a * 2;", None).contains("line-number"));
}

#[test]
fn hunks_apply_out_of_order_and_bad_patches_name_the_line() {
    let patch = "*** Begin Patch\n*** Update File: f\n@@\n four\n-five\n+FIVE\n@@\n one\n-two\n+TWO\n*** End Patch\n";
    let files = parse_apply_patch(patch).expect("a patch");
    let fl_tools_edit::PatchOp::Update { hunks, .. } = &files[0].op else {
        panic!("an update");
    };
    assert_eq!(
        apply_hunks("f", "one\ntwo\nthree\nfour\nfive\n", hunks).as_deref(),
        Ok("one\nTWO\nthree\nfour\nFIVE\n")
    );
    let error = |patch| parse_apply_patch(patch).expect_err("refused");
    assert_eq!(error("x"), "Patch must start with *** Begin Patch");
    assert_eq!(
        error("*** Begin Patch\n*** Delete File: a\n+x\n*** End Patch"),
        "Line 3: Delete File does not take content"
    );
}
