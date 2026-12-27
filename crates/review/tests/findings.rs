//! What a run keeps, drops and counts as read, against real repositories.

use std::path::Path;

use fl_base::testing::temp_dir;
use fl_ports::SubagentChildRequest;
use serde_json::{Value, json};

use crate::support::{Logs, git, has, input, now, prompt, put, review, service, settled};

const GUARD: &str = "export function open(user: User) {\n  if (!user.admin) throw new Error();\n  return secrets;\n}\n";

fn repository(files: &[(&str, &str)]) -> fl_base::testing::TempDir {
    let dir = temp_dir();
    git(&dir, &["init", "-q", "-b", "main"]);
    put(&dir, &[(".gitignore", ".flecten\n")]);
    put(&dir, files);
    commit(&dir);
    dir
}

fn commit(dir: &Path) {
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-qm", "work"]);
}

fn raised(file: &str, evidence: &str, title: &str) -> Value {
    json!({
        "title": title, "severity": "high", "confidence": 75, "file": file, "startLine": 1,
        "evidence": evidence, "body": "Anyone can now read the secrets of the service.",
    })
}

fn report(findings: Value, reviewed: &[&str]) -> Value {
    json!({ "findings": findings, "reviewed": reviewed, "skipped": [] })
}

/// The run of a target whose reviewer always answers `answer`, and what the reviewer was told.
async fn run(dir: &Path, target: Value, answer: Value) -> (Value, String) {
    let (service, calls) = service(dir, Logs::default(), move |_| now(answer.clone()));
    let run = json!(review(&service, input(target, "single")).await);
    let told = calls.all().first().map(prompt).unwrap_or_default();
    (run, told)
}

#[tokio::test]
async fn removed_code_can_be_cited() {
    let dir = repository(&[
        ("src/open.ts", GUARD),
        ("src/gone.ts", "export const check = 1;\n"),
    ]);
    put(
        &dir,
        &[(
            "src/open.ts",
            "export function open(user: User) {\n  return secrets;\n}\n",
        )],
    );
    std::fs::remove_file(dir.join("src/gone.ts")).unwrap();
    let findings = json!([
        raised(
            "src/open.ts",
            "  if (!user.admin) throw new Error();",
            "The guard is gone"
        ),
        raised("src/gone.ts", "export const check = 1;", "A check is gone"),
    ]);
    let answer = report(findings, &["src/open.ts"]);
    let (run, _) = run(&dir, json!({ "kind": "uncommitted" }), answer).await;
    let found = run["findings"].as_array().unwrap();
    assert_eq!(found.len(), 2, "{run}");
    for finding in found {
        assert_eq!(
            (
                &finding["anchored"],
                &finding["confidence"],
                &finding["inChange"]
            ),
            (&json!(true), &json!(75), &json!(true)),
            "{finding}"
        );
    }
    assert!(
        !dir.join(".flecten/reviews")
            .join(format!("{}.diff", run["id"].as_str().unwrap()))
            .exists()
    );
}

#[tokio::test]
async fn a_range_is_read_from_its_own_revision() {
    let dir = repository(&[("src/a.ts", "export const a = 1;\n")]);
    git(&dir, &["checkout", "-q", "-b", "other"]);
    put(&dir, &[("src/new.ts", "export const fresh = 2;\n")]);
    commit(&dir);
    git(&dir, &["checkout", "-q", "main"]);
    let findings = json!([raised("src/new.ts", "export const fresh = 2;", "Fresh")]);
    let answer = report(findings, &["src/new.ts"]);
    let (run, _) = run(
        &dir,
        json!({ "kind": "range", "from": "main..other" }),
        answer,
    )
    .await;
    assert_eq!(
        (&run["scope"]["files"], &run["findings"][0]["anchored"]),
        (&json!(1), &json!(true)),
        "{run}"
    );
}

#[tokio::test]
async fn a_tracked_file_is_read_in_any_folder_and_a_claim_is_not_reading() {
    let dir = repository(&[("release/notes.ts", "export const a = 1;\n")]);
    put(&dir, &[("release/notes.ts", "export const a = 2;\n")]);
    let (change, told) = run(
        &dir,
        json!({ "kind": "uncommitted" }),
        report(json!([]), &[]),
    )
    .await;
    assert!(told.contains("+export const a = 2;"), "{change}");
    // Nothing was shown of an area, and the fake agent opens only what it claims.
    let silent = json!({ "findings": [], "reviewed": [], "skipped": [] });
    let (area, _) = run(
        &dir,
        json!({ "kind": "paths", "paths": [".gitignore"] }),
        silent,
    )
    .await;
    assert_eq!(area["coverage"]["unreviewedCount"], 1, "{area}");
}

#[tokio::test]
async fn rules_behind_a_link_are_followed_and_rounds_count_finished_work_from_one_base() {
    let dir = repository(&[("docs/rules.md", "Report every magic number.\n")]);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("docs/rules.md", dir.join("REVIEW.md")).unwrap();
        commit(&dir);
    }
    put(&dir, &[("src/a.ts", "export const a = 7;\n")]);
    let answer = |request: SubagentChildRequest| {
        assert!(!cfg!(unix) || request.system_prompt.contains("Report every magic number."));
        now(report(json!([]), &[]))
    };
    let (service, _) = service(&dir, Logs::default(), answer);
    let again = || input(json!({ "kind": "uncommitted" }), "single");
    assert_eq!(review(&service, again()).await.round, 1);
    assert_eq!(review(&service, again()).await.round, 2);
    commit(&dir);
    put(&dir, &[("src/a.ts", "export const a = 8;\n")]);
    assert_eq!(review(&service, again()).await.round, 1);
}

#[tokio::test]
async fn an_intended_point_stays_dismissed_under_new_words_until_it_is_taken_back() {
    let dir = repository(&[("src/open.ts", "export const a = 1;\n")]);
    put(&dir, &[("src/open.ts", GUARD)]);
    let title = std::sync::Arc::new(std::sync::Mutex::new("Throws for users".to_owned()));
    let said = title.clone();
    let (service, _) = service(&dir, Logs::default(), move |_| {
        let finding = raised("src/open.ts", "  return secrets;", &said.lock().unwrap());
        now(report(json!([finding]), &["src/open.ts"]))
    });
    let start = || input(json!({ "kind": "uncommitted" }), "single");
    let first = review(&service, start()).await;
    let triage = json!({ "id": first.id, "findingIds": ["f1"], "triage": "intended" });
    service
        .triage(serde_json::from_value(triage).unwrap())
        .await
        .unwrap();
    *title.lock().unwrap() = "Secrets are returned".to_owned();
    let second = json!(review(&service, start()).await);
    assert_eq!(second["findings"][0]["triage"], "intended", "{second}");
    let overview = json!(service.overview().await.unwrap().overview.unwrap());
    assert_eq!(overview["dismissals"][0]["title"], "Throws for users");
    let entry = serde_json::from_value(overview["dismissals"][0].clone()).unwrap();
    let reply = json!(service.forget(entry).await.unwrap().overview.unwrap());
    assert_eq!(reply["dismissals"], json!([]));
    assert_eq!(
        review(&service, start()).await.findings[0].triage.as_str(),
        "open"
    );
}

#[tokio::test]
async fn a_shallow_clone_and_a_sha256_repository_are_told_apart_from_a_new_project() {
    let origin = repository(&[("a.ts", "export const a = 1;\n")]);
    put(&origin, &[("a.ts", "export const a = 2;\n")]);
    commit(&origin);
    let clone = temp_dir();
    let url = format!("file://{}", origin.display());
    git(&clone, &["clone", "-q", "--depth", "1", &url, "."]);
    let (cut, _) = run(
        &clone,
        json!({ "kind": "last-commit" }),
        report(json!([]), &[]),
    )
    .await;
    assert!(cut["error"].as_str().unwrap().contains("shallow"), "{cut}");

    let fresh = temp_dir();
    git(&fresh, &["init", "-q", "--object-format=sha256"]);
    put(&fresh, &[("a.ts", "export const a = 1;\n")]);
    git(&fresh, &["add", "a.ts"]);
    let (new, told) = run(
        &fresh,
        json!({ "kind": "uncommitted" }),
        report(json!([]), &[]),
    )
    .await;
    assert!(told.contains("+export const a = 1;"), "{new}");
}

#[tokio::test]
async fn a_subfolder_is_told_what_lies_outside_and_a_session_keeps_what_it_removed() {
    let dir = repository(&[
        ("core/a.ts", "export const a = 1;\n"),
        ("ui/b.ts", "export const b = 1;\n"),
    ]);
    put(
        &dir,
        &[
            ("core/a.ts", "export const a = 2;\n"),
            ("core/new.ts", "x\n"),
            ("ui/b.ts", "export const b = 2;\n"),
        ],
    );
    let (inner, _) = run(
        &dir.join("ui"),
        json!({ "kind": "uncommitted" }),
        report(json!([]), &[]),
    )
    .await;
    has(&inner, "outside-folder", "2");

    std::fs::remove_file(dir.join("core/a.ts")).unwrap();
    let event = |value: Value| fl_events::Event::parse(value).unwrap();
    let logs = Logs(vec![event(json!({
        "type": "tool.finished", "sessionId": "s1", "result": { "ok": true, "output": "" },
        "call": { "id": "c1", "name": "apply_patch", "args": { "patch": "*** Delete File: core/a.ts" } },
    }))]);
    let (service, calls) = service(&dir, logs, |_| now(report(json!([]), &[])));
    let target = json!({ "kind": "session", "sessionId": "s1" });
    let removed = json!(review(&service, input(target, "single")).await);
    assert_eq!(removed["status"], "done", "{removed}");
    assert!(prompt(&calls.all()[0]).contains("-export const a = 1;"));
}

#[tokio::test]
async fn a_finding_is_saved_at_once_holds_its_quote_and_needs_one_to_be_refuted() {
    let dir = repository(&[("src/open.ts", "export const a = 1;\n")]);
    put(&dir, &[("src/open.ts", GUARD)]);
    let gate = fl_base::Abort::new();
    let (open, root) = (gate.clone(), dir.to_path_buf());
    let (service, _) = service(&dir, Logs::default(), move |request| {
        let (open, root) = (open.clone(), root.clone());
        Box::pin(async move {
            match request.spec.id.as_str() {
                "review-r1" => {
                    // The person rewrites the file while the reviewer is still reading it.
                    std::fs::write(root.join("src/open.ts"), "rewritten\n").unwrap();
                    let finding = raised("src/open.ts", "  return secrets;", "Secrets");
                    report(json!([finding]), &["src/open.ts"])
                }
                "review-r2" => {
                    open.cancelled().await;
                    report(json!([]), &[])
                }
                _ => {
                    json!({ "decisions": [{ "id": "f1", "decision": "refuted", "reason": "It looks fine to me." }] })
                }
            }
        })
    });
    let mut start = input(json!({ "kind": "uncommitted" }), "panel");
    start.lenses = serde_json::from_value(json!([
        { "kind": "builtin", "id": "correctness" }, { "kind": "builtin", "id": "security" },
    ]))
    .unwrap();
    let id = service.start(start).await.unwrap().run.unwrap().id;
    let file = dir.join(".flecten/reviews").join(format!("{id}.json"));
    let saved = async {
        while !std::fs::read_to_string(&file)
            .unwrap()
            .contains("\"Secrets\"")
        {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(std::time::Duration::from_secs(20), saved)
        .await
        .unwrap();
    gate.cancel();
    let run = json!(settled(&service, &id).await);
    let finding = &run["findings"][0];
    assert_eq!(
        (&finding["anchored"], &finding["verification"]),
        (&json!(true), &json!("unresolved")),
        "{run}"
    );
}
