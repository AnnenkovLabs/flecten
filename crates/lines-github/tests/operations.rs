//! What the `github` tool does by itself, what it asks first, and which news reach a line.

use std::path::Path;
use std::sync::{Arc, Mutex};

use fl_atlas::lines::{code_rules, github_standards, line_prompt, with_code_rules};
use fl_base::{Abort, BoxFuture, Result};
use fl_events::approval::{
    ApprovalChoice, ApprovalOutcome, ApprovalPrompt, ApprovalResolver, PermissionAction,
    PermissionPolicy, PermissionRule,
};
use fl_policy::{RuleEngine, RuleEngineOptions};
use fl_ports::testing::{text_turn, tool_context};
use fl_ports::{ApprovalGate, GitHubChannel, PermissionEngine, Tool, ToolContext};
use fl_proto_services::lines::LinesDecision;
use serde_json::{Value, json};

use crate::fake::{REPO, issue};
use crate::flows::{World, path, quiet, world, world_since};
use crate::support::{lock, until};

/// A person who answers every card the same way.
pub struct Person {
    allows: Mutex<bool>,
    cards: Mutex<Vec<String>>,
}

struct Gate(Arc<Person>);

impl ApprovalGate for Gate {
    fn wait(
        &self,
        prompt: ApprovalPrompt,
        _: Abort,
        _: Option<Arc<dyn PermissionEngine>>,
    ) -> BoxFuture<'static, Result<ApprovalOutcome>> {
        assert!(prompt.human_only);
        lock(&self.0.cards).push(prompt.request.target.unwrap());
        let choice = match *lock(&self.0.allows) {
            true => ApprovalChoice::AllowOnce,
            false => ApprovalChoice::Deny,
        };
        let by = ApprovalResolver::User;
        Box::pin(async move {
            Ok(ApprovalOutcome {
                choice,
                by,
                feedback: None,
            })
        })
    }
}

pub fn asking(cwd: &Path) -> (ToolContext, Arc<Person>) {
    let person = Arc::new(Person {
        allows: Mutex::new(true),
        cards: Mutex::default(),
    });
    let rules = vec![PermissionRule::new(
        PermissionAction::Network,
        PermissionPolicy::Ask,
    )];
    let engine = RuleEngine::new(
        RuleEngineOptions {
            rules,
            ..Default::default()
        },
        None,
        None,
    );
    let mut context = tool_context(cwd);
    context.permissions = Some(Arc::new(engine));
    context.approvals = Some(Arc::new(Gate(person.clone())));
    (context, person)
}

async fn run(tool: &dyn Tool, context: &ToolContext, mut args: Value) -> Result<String, String> {
    args["repo"] = REPO.into();
    let done = tool.execute(args, context.clone()).await;
    done.map(|result| result.output)
        .map_err(|error| error.message)
}

fn update(number: i64, sha: &str) -> Value {
    let mut pull = issue(number, "dependabot[bot]", &format!("Bump lib {number}"));
    pull["created_at"] = "2020-01-01T00:00:00Z".into();
    pull["head"] = json!({ "ref": format!("dependabot/{number}"), "sha": sha.repeat(40),
        "repo": { "full_name": REPO } });
    pull["base"] = json!({ "ref": "main", "sha": "b".repeat(40), "repo": { "full_name": REPO } });
    pull
}

#[tokio::test]
async fn alerts_hide_the_secret_and_a_missing_permission_is_named() {
    let World {
        stage,
        fake,
        github,
    } = &world_since(Vec::new(), 0).await;
    let granted = json!({ "metadata": "read", "contents": "write", "pull_requests": "write" });
    let page = "https://github.com/settings/installations/5";
    let own = json!([{ "id": 5, "account": { "login": "alice", "type": "User" },
        "permissions": granted, "html_url": page }]);
    let mut asked = granted.clone();
    asked["issues"] = "write".into();
    fake.on("GET", "/app", 200, json!({ "permissions": asked }));
    fake.on("GET", "/app/installations", 200, own);
    let repositories = json!({ "repositories": [{ "full_name": REPO, "default_branch": "main" }] });
    fake.on("GET", "/installation/repositories", 200, repositories);
    let leak = json!([{ "number": 3, "html_url": "https://github.com/s/3", "secret_type": "token",
        "secret": "ghp_LEAKED" }]);
    fake.on("GET", &path("/secret-scanning/alerts"), 200, leak);
    let place = json!([{ "type": "commit",
        "details": { "path": ".env", "start_line": 2, "commit_sha": "e".repeat(40) } }]);
    fake.on(
        "GET",
        &path("/secret-scanning/alerts/3/locations"),
        200,
        place,
    );
    fake.on("GET", &path("/dependabot/alerts"), 200, json!([]));
    let refused = json!({ "message": "Resource not accessible by integration" });
    fake.on("GET", &path("/code-scanning/alerts"), 403, refused);
    lock(&fake.state).accepted = "security_events=read";

    // What the App lacks and what an installation has not accepted, each with its page.
    let state = serde_json::to_value(github.state().await.unwrap()).unwrap();
    let needs = state["needs"].as_array().unwrap();
    assert_eq!(needs[0]["step"], "app");
    let app = "https://github.com/settings/apps/flecten-test/permissions";
    assert_eq!(needs[0]["url"], app);
    assert_eq!(
        (&needs[1]["step"], &needs[1]["url"]),
        (&json!("accept"), &json!(page))
    );
    assert_eq!(
        needs[1]["permissions"],
        json!([{ "name": "issues", "level": "write" }])
    );

    let (context, _) = asking(Path::new(&stage.project));
    let tool = github.tool(&stage.line().id, false);
    let report = run(&*tool, &context, json!({ "operation": "alerts" }))
        .await
        .unwrap();
    assert!(
        report.contains(".env:2") && !report.contains("ghp_LEAKED"),
        "{report}"
    );
    assert!(
        report.contains("permission security_events (read)"),
        "{report}"
    );
    // What GitHub refuses is told in words. Its code would become a field of the result.
    let missing = json!({ "operation": "issue", "repo": REPO, "number": 404 });
    let error = tool.execute(missing, context.clone()).await.unwrap_err();
    assert_eq!(error.code, fl_base::codes::INTERNAL, "{}", error.message);
    let asked = lock(&fake.state).asked.clone();
    let secrets: Vec<_> = asked
        .iter()
        .filter(|url| url.contains("secret-scanning/alerts?"))
        .collect();
    assert!(!secrets.is_empty() && secrets.iter().all(|url| url.contains("hide_secret=true")));
    stage.home.stop().await.unwrap();
}

#[tokio::test]
async fn several_merges_are_one_card_and_routine_work_of_the_person_needs_none() {
    let World {
        stage,
        fake,
        github,
    } = &world(Vec::new()).await;
    let methods = json!({ "data": { "repository": { "mergeCommitAllowed": false,
        "squashMergeAllowed": true, "rebaseMergeAllowed": false, "viewerDefaultMergeMethod": "SQUASH" } } });
    fake.on("POST", "/graphql", 200, methods);
    for (number, sha) in [(21, "c"), (22, "d")] {
        fake.on(
            "GET",
            &path(&format!("/pulls/{number}")),
            200,
            update(number, sha),
        );
        fake.on(
            "PUT",
            &path(&format!("/pulls/{number}/merge")),
            200,
            json!({}),
        );
    }
    for (method, rest) in [
        ("POST", "/actions/runs/5/rerun-failed-jobs"),
        ("POST", "/pulls/21/reviews"),
        ("PATCH", "/issues/21"),
        ("PATCH", "/pulls/21"),
        ("PATCH", "/dependabot/alerts/1"),
    ] {
        fake.on(method, &path(rest), 200, json!({}));
    }
    let (context, person) = asking(Path::new(&stage.project));
    let line = stage.line();
    let tool = github.tool(&line.id, false);
    let cards = || std::mem::take(&mut *lock(&person.cards));
    let run = |args: Value| run(&*tool, &context, args);

    // Missing fields are named together, before anyone is asked.
    let missing = run(json!({ "operation": "describe" })).await.unwrap_err();
    assert_eq!(missing, "describe needs number and body.");
    assert!(cards().is_empty());

    let merge = json!({ "operation": "merge", "numbers": [21, 22] });
    *lock(&person.allows) = false;
    let refused = run(merge.clone()).await.unwrap_err();
    assert!(refused.contains("did not approve"), "{refused}");
    assert!(fake.sent("PUT", &path("/pulls/21/merge")).is_empty());
    cards();
    *lock(&person.allows) = true;
    assert_eq!(run(merge).await.unwrap(), "Merged #21.\nMerged #22.");
    let card = cards();
    assert_eq!(card.len(), 1);
    assert!(
        card[0].contains("#21 Bump lib 21") && card[0].contains("#22 Bump lib 22"),
        "{card:?}"
    );
    let bound = json!({ "sha": "c".repeat(40), "merge_method": "squash" });
    assert_eq!(fake.sent("PUT", &path("/pulls/21/merge")), [bound]);

    // A turn of its own asks for everything.
    run(json!({ "operation": "rerun", "run": 5 }))
        .await
        .unwrap();
    assert_eq!(cards().len(), 1);
    // In the turn of the person only an approval and an alert need a card.
    stage.say(&line, "Look after the updates").await;
    let own = lock(&line.book).journal.last().unwrap().entry.id.clone();
    lock(&line.book).current = Some(own);
    run(json!({ "operation": "rerun", "run": 5 }))
        .await
        .unwrap();
    // A push after the line read the pull request does not inherit its review.
    run(json!({ "operation": "diff", "number": 21 }))
        .await
        .unwrap();
    fake.on("GET", &path("/pulls/21"), 200, update(21, "e"));
    let said =
        json!({ "operation": "review", "number": 21, "verdict": "comment", "body": "Read it." });
    run(said).await.unwrap();
    let posted = fake.sent("POST", &path("/pulls/21/reviews"));
    assert_eq!(posted[0]["commit_id"], "c".repeat(40));
    run(json!({ "operation": "close", "number": 21, "reason": "duplicate" }))
        .await
        .unwrap();
    assert_eq!(cards(), Vec::<String>::new());
    run(json!({ "operation": "review", "number": 21, "verdict": "approve" }))
        .await
        .unwrap();
    let alert = json!({ "operation": "dismiss_alert", "kind": "dependabot", "number": 1, "reason": "not_used" });
    run(alert).await.unwrap();
    assert_eq!(cards().len(), 2);
    stage.home.stop().await.unwrap();
}

#[tokio::test]
async fn failing_updates_and_a_new_alert_wake_a_line_once() {
    let turns = vec![text_turn("noted"), text_turn("noted")];
    let World {
        stage,
        fake,
        github,
    } = &world(turns).await;
    quiet(fake);
    let updates = [update(21, "c"), update(22, "d")];
    fake.on("GET", &path("/pulls"), 200, json!(updates));
    for (number, sha) in [(21, "c"), (22, "d")] {
        let check = json!({ "check_runs": [{ "id": number, "name": "test", "status": "completed",
            "conclusion": "failure", "head_sha": sha.repeat(40) }] });
        let at = path(&format!("/commits/{}/check-runs", sha.repeat(40)));
        fake.on("GET", &at, 200, check);
        fake.on(
            "GET",
            &path(&format!("/pulls/{number}")),
            200,
            updates[number - 21].clone(),
        );
    }
    fake.on("GET", &path("/dependabot/alerts"), 200, json!([]));
    let line = stage.line();
    let told = || -> Vec<_> {
        let is_news = |key: &String| key.starts_with("github:dependencies:");
        let book = lock(&line.book);
        let rows = book
            .journal
            .iter()
            .filter(|row| row.dedupe_key.as_ref().is_some_and(is_news));
        rows.map(|row| (row.entry.decision, row.entry.excerpt.clone()))
            .collect()
    };
    let settled = |count: usize| {
        let told = told();
        told.len() == count && told.iter().all(|row| row.0 != LinesDecision::Woke)
    };
    github.poll().await.unwrap();
    until("the updates", || settled(1)).await;
    assert!(
        told()[0]
            .1
            .as_deref()
            .is_some_and(|text| text.contains("Dependency news")),
        "{:?}",
        told()[0]
    );
    let alert = json!([{ "number": 9, "html_url": "https://github.com/d/9",
        "security_advisory": { "severity": "critical", "summary": "Bad" },
        "dependency": { "package": { "name": "lib" } } }]);
    fake.on("GET", &path("/dependabot/alerts"), 200, alert);
    github.poll().await.unwrap();
    until("the alert", || settled(2)).await;
    github.poll().await.unwrap();
    assert!(settled(2));
    stage.home.stop().await.unwrap();
}

#[tokio::test]
async fn the_rules_of_code_work_come_with_the_prompt_and_with_every_brief() {
    let World { stage, .. } = &world(vec![text_turn("noted")]).await;
    let line = stage.line();
    let own = lock(&line.book).line.clone();
    assert_eq!(line_prompt(&own), [github_standards(), code_rules()]);
    assert!(code_rules().contains("## Rules for code work"));
    assert!(
        !code_rules().contains("license: MIT"),
        "the frontmatter stays out"
    );
    assert_eq!(
        with_code_rules(&own, "Fix it"),
        format!("Fix it\n\n{}", code_rules())
    );
    stage.say(&line, "hi").await;
    assert!(
        stage.model.requests()[0]
            .system
            .contains(&github_standards())
    );
    stage.home.stop().await.unwrap();
}

#[tokio::test]
async fn a_feed_that_did_not_change_is_not_sent_again() {
    let world = world(Vec::new()).await;
    quiet(&world.fake);
    world.github.poll().await.unwrap();
    assert_eq!(lock(&world.fake.state).unchanged, 0);
    world.github.poll().await.unwrap();
    assert!(lock(&world.fake.state).unchanged > 0);
    world.stage.home.stop().await.unwrap();
}
