//! Whole reviews, from the agents that are asked to the run that is kept.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use fl_ports::SubagentChildRequest;
use serde_json::{Value, json};

use crate::support::{
    Logs, PAY, UTIL, covered, finding, has, input, now, plain, prompt, review, service,
};

/// Confirms every candidate that does not name `refuted`.
fn verdicts(request: &SubagentChildRequest, refuted: &str) -> Value {
    let text = prompt(request);
    let decide = |block: &str| {
        let id = block.lines().next().unwrap();
        let decision = if block.contains(refuted) {
            "refuted"
        } else {
            "confirmed"
        };
        let quote = json!({ "file": "src/util.ts", "startLine": 2, "quote": "  return value;" });
        json!({ "id": id, "decision": decision, "reason": "Line 2 says so.", "evidence": quote })
    };
    json!({ "decisions": text.split("\n### ").skip(1).map(decide).collect::<Vec<_>>() })
}

/// `role:lens@model:status` of every agent.
fn jobs(run: &Value) -> Vec<String> {
    let text = |job: &Value, key: &str| job[key].as_str().unwrap_or_default().to_owned();
    let jobs = run["jobs"].as_array().unwrap().iter();
    jobs.map(|job| {
        ["role", "lens", "model", "status"]
            .map(|key| text(job, key))
            .join(" ")
    })
    .collect()
}

#[tokio::test]
async fn a_panel_checks_each_defect_once_and_keeps_refuted_ones_apart() {
    let dir = plain(&[("src/pay.ts", PAY), ("src/util.ts", UTIL)]);
    let (service, calls) = service(&dir, Logs::default(), |request| {
        now(match request.spec.id.as_str() {
            "review-v1" => verdicts(&request, "src/util.ts"),
            "review-r1" => covered(json!([finding(75)])),
            _ => {
                let mut same = finding(100);
                same["title"] = "Charge divides the amount by zero".into();
                covered(json!([same, {
                    "title": "Identity returns raw input", "severity": "medium", "confidence": 75,
                    "file": "src/util.ts", "startLine": 2, "evidence": "  return value;",
                    "body": "The id helper hands its input back unchanged, so callers receive raw text.",
                }]))
            }
        })
    });
    let mut input = input(json!({ "kind": "project" }), "panel");
    let both = json!([{ "kind": "builtin", "id": "correctness" }, { "kind": "builtin", "id": "security" }]);
    input.lenses = serde_json::from_value(both).unwrap();
    input.note = Some("Money paths matter most.".into());
    let run = json!(review(&service, input).await);
    assert_eq!(run["status"], "done");
    assert_eq!(
        jobs(&run),
        [
            "reviewer correctness openai/gpt-5 done",
            "reviewer security openai/gpt-5 done",
            "verifier  openai/gpt-5 done",
        ]
    );
    let found = run["findings"].as_array().unwrap();
    assert_eq!(found.len(), 2);
    assert_eq!(
        (&found[0]["verification"], &found[1]["verification"]),
        (&json!("confirmed"), &json!("refuted"))
    );
    assert_eq!(found[0]["sources"].as_array().unwrap().len(), 2);
    let coverage = &run["coverage"];
    assert_eq!(
        [
            &coverage["total"],
            &coverage["reviewed"],
            &coverage["unreviewedCount"]
        ],
        [2, 2, 0]
    );
    assert_eq!(
        (&run["incomplete"], &run["verdict"]),
        (&json!(false), &json!("attention"))
    );
    assert_eq!(run["score"].as_f64(), Some(85.0));
    assert_eq!(
        (
            run["usage"]["input"].as_f64(),
            run["usage"]["output"].as_f64()
        ),
        (Some(30.0), Some(15.0))
    );

    let first = calls
        .all()
        .into_iter()
        .find(|call| call.spec.id == "review-r1")
        .unwrap();
    assert!(
        first
            .system_prompt
            .contains("# Mode: specialist on a panel")
    );
    assert!(
        first
            .system_prompt
            .contains("## User note\n\nMoney paths matter most.")
    );
    assert_eq!(
        (first.budget.max_tokens, first.budget.max_turns),
        (Some(2_000_000), None)
    );
    assert_eq!(
        first.allowed_tools,
        ["read", "media_read", "grep", "glob", "lsp"]
    );
    assert!(
        json!(first.permissions)
            .as_array()
            .unwrap()
            .contains(&json!({ "action": "write", "policy": "deny" }))
    );
    assert_eq!(first.spec.model.as_deref(), Some("gpt-5"));
    assert!(prompt(&first).contains("src/pay.ts (as it stands)"));
}

#[tokio::test]
async fn a_failed_reviewer_or_an_unread_file_leaves_the_run_incomplete() {
    let dir = plain(&[("src/pay.ts", PAY), ("src/util.ts", UTIL)]);
    let project = || input(json!({ "kind": "project" }), "single");
    let (broken, _) = service(&dir, Logs::default(), |_| now(json!("model unavailable")));
    let run = json!(review(&broken, project()).await);
    assert_eq!(
        (&run["status"], &run["incomplete"]),
        (&json!("done"), &json!(true))
    );
    assert_eq!(
        (&run["jobs"][0]["status"], &run["jobs"][0]["error"]),
        (&json!("failed"), &json!("model unavailable"))
    );
    has(&run, "reviewer-failed", "r1: model unavailable");
    assert_eq!(run["coverage"]["unreviewedCount"], 2);

    let (partial, _) = service(&dir, Logs::default(), |_| {
        now(json!({
            "findings": [], "reviewed": ["src/pay.ts"], "notes": "Ran out of budget.",
            "skipped": [{ "file": "src/util.ts", "reason": "out of budget" }],
        }))
    });
    let run = json!(review(&partial, project()).await);
    assert_eq!(
        (&run["round"], &run["verdict"], &run["incomplete"]),
        (&json!(2), &json!("clean"), &json!(true))
    );
    let coverage = &run["coverage"];
    assert_eq!(
        [
            &coverage["total"],
            &coverage["reviewed"],
            &coverage["unreviewedCount"]
        ],
        [2, 1, 0]
    );
    let skipped =
        json!([{ "path": "src/util.ts", "reason": "declared", "detail": "out of budget" }]);
    assert_eq!(coverage["skipped"], skipped);
    has(&run, "reviewer-note", "r1: Ran out of budget.");
}

#[tokio::test]
async fn an_agent_finds_the_files_of_a_scope_in_words() {
    let dir = plain(&[("src/pay.ts", PAY), ("src/util.ts", UTIL)]);
    let (found, calls) = service(&dir, Logs::default(), |request| {
        now(if request.spec.id == "review-brief" {
            json!({ "paths": ["./src/pay.ts", "src/nowhere/**"] })
        } else {
            covered(json!([finding(75)]))
        })
    });
    let words = |text: &str| input(json!({ "kind": "brief", "text": text }), "single");
    let run = json!(review(&found, words("  The charge math  ")).await);
    assert_eq!(
        (&run["status"], &run["note"]),
        (&json!("done"), &json!("The charge math"))
    );
    assert_eq!(
        (&run["scope"]["kind"], &run["scope"]["files"]),
        (&json!("area"), &json!(1))
    );
    assert_eq!(
        (&run["coverage"]["total"], &run["coverage"]["reviewed"]),
        (&json!(1), &json!(1))
    );
    let calls = calls.all();
    assert_eq!(
        run["usage"]["input"].as_f64(),
        Some(calls.len() as f64 * 10.0)
    );
    assert_eq!(calls[0].spec.id, "review-brief");
    assert_eq!(
        calls[0].allowed_tools,
        ["read", "media_read", "grep", "glob", "lsp"]
    );
    assert!(
        calls[0]
            .system_prompt
            .contains("# Scope from a description")
    );
    let asked = prompt(&calls[0]);
    assert!(
        asked.contains("## Description from the user\n\nThe charge math")
            && asked.contains("src/util.ts")
    );
    assert!(
        calls[1]
            .system_prompt
            .contains("## User note\n\nThe charge math")
    );
    assert!(prompt(&calls[1]).contains("src/pay.ts (as it stands)"));

    let (lost, calls) = service(&dir, Logs::default(), |_| {
        now(json!({ "paths": ["src/nowhere/**"] }))
    });
    let run = json!(review(&lost, words("Billing")).await);
    assert_eq!(run["status"], "failed");
    assert_eq!(run["error"], "No project files match this description.");
    assert_eq!(calls.ids().len(), 1);
}

#[tokio::test]
async fn a_swarm_adds_a_challenger_and_a_judge_within_the_limit_of_sessions() {
    let dir = plain(&[("src/pay.ts", PAY)]);
    let (flying, peak) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let most = peak.clone();
    let (service, calls) = service(&dir, Logs::default(), move |request| {
        let (flying, peak) = (flying.clone(), peak.clone());
        Box::pin(async move {
            peak.fetch_max(flying.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(30)).await;
            flying.fetch_sub(1, Ordering::SeqCst);
            match request.spec.id.as_bytes()[7] {
                b'v' => verdicts(&request, "nothing here"),
                b'j' => json!({ "summary": "Fix f1 before shipping." }),
                _ => covered(json!([finding(75)])),
            }
        })
    });
    let mut input = input(json!({ "kind": "project" }), "swarm");
    let models = json!([{ "provider": "openai", "model": "gpt-5" }, { "provider": "anthropic", "model": "claude" }]);
    input.models = serde_json::from_value(models).unwrap();
    let run = json!(review(&service, input).await);
    assert_eq!(most.load(Ordering::SeqCst), 2);
    assert_eq!(
        jobs(&run),
        [
            "reviewer correctness openai/gpt-5 done",
            "reviewer correctness anthropic/claude done",
            "reviewer adversarial openai/gpt-5 done",
            "verifier  openai/gpt-5 done",
            "judge  openai/gpt-5 done",
        ]
    );
    assert_eq!(run["findings"].as_array().unwrap().len(), 1);
    assert_eq!(run["findings"][0]["verification"], "confirmed");
    assert_eq!(
        (&run["summary"], &run["stage"]),
        (&json!("Fix f1 before shipping."), &json!("done"))
    );
    assert!(prompt(calls.all().last().unwrap()).contains("## Coverage ledger"));
}

#[tokio::test]
async fn a_failed_reviewer_starts_again_and_one_defect_in_two_wordings_is_told_once() {
    let dir = plain(&[("src/pay.ts", PAY), ("src/util.ts", UTIL)]);
    let failed = std::sync::atomic::AtomicBool::new(false);
    let (service, calls) = service(&dir, Logs::default(), move |request| {
        now(match request.spec.id.as_str() {
            "review-r1" if !failed.swap(true, std::sync::atomic::Ordering::SeqCst) => {
                json!("connection lost")
            }
            "review-r2" => {
                let mut other = finding(90);
                other["title"] = "Refunds show Infinity".into();
                other["body"] = "Buyers see a broken total.".into();
                covered(json!([other]))
            }
            "review-s1" => json!({ "same": [
                { "first": "f2", "second": "f1" }, { "first": "f1", "second": "f9" },
            ] }),
            id if id.starts_with("review-r") => covered(json!([finding(90)])),
            _ => json!({ "decisions": [] }),
        })
    });
    let mut asked = input(json!({ "kind": "project" }), "panel");
    let both = json!([{ "kind": "builtin", "id": "correctness" }, { "kind": "builtin", "id": "security" }]);
    asked.lenses = serde_json::from_value(both).unwrap();
    asked.models = serde_json::from_value(json!([
        { "provider": "openai", "model": "gpt-5" }, { "provider": "anthropic", "model": "opus" },
    ]))
    .unwrap();
    let run = json!(review(&service, asked).await);
    let ids = calls.ids();
    assert_eq!(ids.iter().filter(|id| *id == "review-r1").count(), 2);
    assert_eq!(run["jobs"][0]["status"], "done", "{run}");
    assert!(ids.contains(&"review-s1".to_owned()), "{ids:?}");
    let findings = run["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 1, "{run}");
    assert_eq!(findings[0]["sources"].as_array().unwrap().len(), 2);
}
