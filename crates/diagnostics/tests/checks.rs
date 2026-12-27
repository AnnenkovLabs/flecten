use std::path::PathBuf;
use std::sync::Arc;

use fl_base::Abort;
use fl_diagnostics::{DiagnosticsService, compute_diagnostic_delta, run_fast_native_check};
use fl_ports::{DiagnosticItem, FileDiagnostics};

fn item(line: u32, message: &str) -> DiagnosticItem {
    DiagnosticItem {
        file: "a".into(),
        line,
        column: 1,
        severity: None,
        code: Some("X".into()),
        source: None,
        message: message.into(),
    }
}

#[test]
fn a_moved_message_is_not_new_but_a_second_one_is() {
    let before = [item(1, "bad")];
    let after = [item(5, "bad "), item(7, "bad"), item(8, "worse")];
    let delta = compute_diagnostic_delta(&before, &after);
    assert_eq!(delta, after[1..]);
}

#[tokio::test]
async fn a_write_that_breaks_json_or_typescript_is_told() {
    let dir = fl_base::testing::temp_dir();
    let cwd: &std::path::Path = &dir;
    let service = DiagnosticsService::new(cwd, Arc::new(|| false));
    for (name, good, bad) in [
        ("a.json", "{\"ok\": true}\n", "{\"ok\": "),
        ("a.ts", "const a: number = 1;\n", "const a: number = ;\n"),
    ] {
        let paths: [PathBuf; 1] = [cwd.join(name)];
        std::fs::write(&paths[0], good).unwrap();
        let before = service.before_write(&paths, Abort::new()).await.unwrap();
        std::fs::write(&paths[0], bad).unwrap();
        let delta = service
            .after_write(&paths, before, Abort::new())
            .await
            .unwrap();
        assert_eq!(delta.len(), 1, "{name}");
    }
    assert!(service.drain_pending().is_empty());
    assert!(!service.has_language_server());
    service.dispose().await;
}

#[tokio::test]
async fn an_old_json_error_that_moved_is_not_new() {
    let dir = fl_base::testing::temp_dir();
    let path = dir.join("a.json");
    let signal = Abort::new();
    let first = run_fast_native_check(&path, "{,}", &dir, &signal).await;
    let moved = run_fast_native_check(&path, "\n\n{,}", &dir, &signal).await;
    assert!(compute_diagnostic_delta(&first, &moved).is_empty());
}

#[cfg(unix)]
#[tokio::test]
async fn python_and_shell_errors_come_with_their_lines() {
    let dir = fl_base::testing::temp_dir();
    let cwd: &std::path::Path = &dir;
    let signal = Abort::new();
    // A module of the workspace with the name of a library module must not run.
    std::fs::write(cwd.join("json.py"), "open('ran', 'w')\n").unwrap();
    for (name, text) in [("a.py", "x = 1\ndef (:\n"), ("a.sh", "echo\nif then\n")] {
        let path = cwd.join(name);
        std::fs::write(&path, text).unwrap();
        let found = run_fast_native_check(&path, text, cwd, &signal).await;
        assert_eq!(found.first().map(|item| item.line), Some(2), "{found:?}");
    }
    assert!(!cwd.join("ran").exists());
}
