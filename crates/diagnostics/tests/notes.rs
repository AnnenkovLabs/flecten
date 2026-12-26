use fl_diagnostics::PostWriteChecks;
use fl_ports::testing::tool_context;
use fl_ports::{PostWriteNotes, WrittenFile};

#[tokio::test]
async fn lists_unread_callers_and_new_parse_errors() {
    let dir = fl_base::testing::temp_dir();
    let cwd = fl_base::paths::resolve(&dir);
    std::fs::write(cwd.join("lib.py"), "def total(a, b):\n    return a + b\n").unwrap();
    std::fs::write(
        cwd.join("app.py"),
        "from lib import total\nprint(total(1))\n",
    )
    .unwrap();
    let written = |name: &str, before: &str, after: &str| WrittenFile {
        path: cwd.join(name),
        before: Some(before.into()),
        after: Some(after.into()),
    };
    let notes = |file| PostWriteChecks.post_write_notes(vec![file], tool_context(&cwd), false);

    let changed = written(
        "lib.py",
        "def total(a):\n    return a\n",
        "def total(a, b):\n    return a + b\n",
    );
    let text = notes(changed).await;
    assert!(text.starts_with("## Unvisited Callers Checklist"), "{text}");
    assert!(text.contains("- `total`: `def total(a):` -> `def total(a, b):`"));
    assert!(text.contains("- [ ] `app.py:2` (`total`): `print(total(1))`"));

    let read = tool_context(&cwd);
    read.reads.record(&cwd.join("app.py").to_string_lossy(), "");
    let changed = written(
        "lib.py",
        "def total(a):\n    return a\n",
        "def total(a, b):\n    return a + b\n",
    );
    assert_eq!(
        PostWriteChecks
            .post_write_notes(vec![changed], read, false)
            .await,
        ""
    );

    let body = written(
        "lib.py",
        "def total(a, b):\n    return a + b\n",
        "def total(a, b):\n    return b + a\n",
    );
    assert_eq!(notes(body).await, "");

    let broken = written("a.ts", "const a = 1;\n", "const a = ;\n");
    assert_eq!(
        notes(broken).await,
        "Syntax check: a.ts has 1 parse error(s) after this change (0 before), near line 1."
    );
}
