use std::collections::HashMap;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use fl_lines_github::{Bases, GitHub};
use fl_ports::GitHubChannel;
use fl_ports::testing::{Turn, text_turn};
use serde_json::{Value, json};

use crate::fake::{Fake, REPO, comment, issue};
use crate::formats::private_key;
use crate::support::{Stage, call, lock, row, until};

pub fn git(cwd: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "user.name=T", "-c", "user.email=t@example.com"])
        .args(args)
        .current_dir(cwd)
        .output()
        .unwrap();
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "git {args:?}: {error}");
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

pub struct World {
    pub stage: Stage,
    pub fake: Fake,
    pub github: GitHub,
}

/// A connected App, installed on the repository of the stage's project.
pub async fn world(turns: Vec<Turn>) -> World {
    world_since(turns, fl_base::time::now_ms()).await
}

/// The same, last compared with GitHub at `refreshed_at`.
pub async fn world_since(turns: Vec<Turn>, refreshed_at: i64) -> World {
    world_with(turns, refreshed_at, |_| json!({})).await
}

/// The same with more in the saved state of the channel.
pub async fn world_with(
    turns: Vec<Turn>,
    refreshed_at: i64,
    saved: impl FnOnce(&str) -> Value,
) -> World {
    let fake = Fake::start().await;
    let stage = Stage::idle(turns, &[]);
    let root = fl_base::paths::real_path(&stage.profile).unwrap();
    let project = Path::new(&stage.project);
    git(project, &["init", "-b", "main"]);
    let remote = format!("https://github.com/{REPO}.git");
    git(project, &["remote", "add", "origin", &remote]);
    let index = json!({ "version": 1, "projects": [{
        "path": stage.project, "name": "project", "trust": "trusted",
        "lastOpenedAt": "2026-01-01T00:00:00.000Z",
    }] });
    std::fs::write(root.join("projects.json"), index.to_string()).unwrap();
    let mut store = json!({
        "app": { "id": 1, "slug": "flecten-test", "botLogin": "flecten-test[bot]" },
        "personLogin": "alice",
        "installations": [{ "id": 5, "account": "alice", "type": "User",
            "repositories": [{ "fullName": REPO, "defaultBranch": "main" }] }],
        "refreshedAt": refreshed_at,
    });
    let saved = saved(&stage.project);
    let saved = saved.as_object().into_iter().flatten();
    store
        .as_object_mut()
        .unwrap()
        .extend(saved.map(|(k, v)| (k.clone(), v.clone())));
    std::fs::write(root.join("lines/github.json"), store.to_string()).unwrap();
    let secrets = [("lines.github.privateKey".to_owned(), private_key())];
    let secrets: HashMap<_, _> = secrets.into_iter().collect();
    let secrets = secrets.into_iter().collect();
    fl_config::save_secrets(&root, secrets, Vec::new())
        .await
        .unwrap();
    let bases = Bases {
        api: fake.url.clone(),
        git: format!("{}/remotes/", root.display()),
    };
    let github = GitHub::with_bases(&stage.home, bases).unwrap();
    stage.home.connect_github(Arc::new(github.clone()));
    stage.home.init().await.unwrap();
    lock(&stage.line().book).line.github = true;
    fake.on(
        "POST",
        "/app/installations/5/access_tokens",
        201,
        json!({ "token": "installation-token", "expires_at": "2100-01-01T00:00:00Z" }),
    );
    World {
        stage,
        fake,
        github,
    }
}

pub fn path(rest: &str) -> String {
    format!("/repos/{REPO}{rest}")
}

/// Feeds with nothing in them.
pub fn quiet(fake: &Fake) {
    for rest in ["/issues/comments", "/pulls/comments", "/issues", "/pulls"] {
        fake.on("GET", &path(rest), 200, json!([]));
    }
}

#[tokio::test]
async fn a_mention_is_answered_in_one_comment_even_after_github_failed_once() {
    let reply = |body: &str| {
        let args = json!({ "operation": "reply", "repo": REPO, "number": 7, "body": body });
        call(body, "github", args)
    };
    let world = world(vec![reply("First"), text_turn("done")]).await;
    let World {
        stage,
        fake,
        github,
    } = &world;
    quiet(fake);
    fake.on("GET", &path("/issues/7"), 200, issue(7, "bob", "Parser"));
    let mention = comment(100, "bob", "@flecten-test why?");
    fake.on("GET", &path("/issues/comments"), 200, json!([mention]));
    let permission = path("/collaborators/bob/permission");
    fake.on("GET", &permission, 502, json!({ "message": "Bad gateway" }));
    fake.on(
        "POST",
        &path("/issues/7/comments"),
        201,
        json!({
            "id": 900, "html_url": "https://github.com/c/900",
        }),
    );
    fake.on("PATCH", &path("/issues/comments/900"), 200, json!({}));

    // The baseline puts the cursor before the comment.
    github.poll().await.unwrap();
    let line = stage.line();
    assert!(row(&line, |r| r.dedupe_key.is_some()).is_none());

    // The same comment is read again once GitHub answers.
    fake.on("GET", &permission, 200, json!({ "permission": "write" }));
    github.poll().await.unwrap();
    until("the reply", || {
        !fake.sent("POST", &path("/issues/7/comments")).is_empty()
    })
    .await;
    let body = fake.sent("POST", &path("/issues/7/comments"))[0]["body"].clone();
    let body = body.as_str().unwrap();
    assert!(
        body.starts_with("First\n\n<sub>Flecten · Lines</sub>"),
        "{body}"
    );
    until("the thread knows its comment", || {
        lock(&line.book)
            .threads
            .iter()
            .any(|t| t.id == "github-acme-widgets-7" && t.github.is_some())
    })
    .await;
    stage.home.stop().await.unwrap();
}

#[tokio::test]
async fn a_label_wakes_once_through_webhook_and_poll_and_outsiders_are_skipped() {
    let world = world(Vec::new()).await;
    let World {
        stage,
        fake,
        github,
    } = &world;
    quiet(fake);
    let events = json!([{ "event": "labeled", "actor": { "login": "eve" },
        "label": { "name": "flecten" }, "created_at": "2026-01-02T03:04:05Z" }]);
    fake.on("GET", &path("/issues/7/events"), 200, events);
    fake.on(
        "GET",
        &path("/collaborators/eve/permission"),
        404,
        json!({ "message": "no" }),
    );
    let delivery = json!({
        "action": "labeled", "repository": { "full_name": REPO },
        "issue": issue(7, "eve", "Parser"), "sender": { "login": "eve" },
        "label": { "name": "flecten" },
    })
    .to_string();
    github.deliver("d1", "issues", &delivery).await.unwrap();
    github.deliver("d2", "issues", &delivery).await.unwrap();
    // The poll sees the label as new and finds the same event.
    fake.on("GET", &path("/issues"), 200, json!([]));
    github.poll().await.unwrap();
    fake.on(
        "GET",
        &path("/issues"),
        200,
        json!([issue(7, "eve", "Parser")]),
    );
    github.poll().await.unwrap();
    let line = stage.line();
    let skipped = lock(&line.book)
        .journal
        .iter()
        .filter(|r| {
            r.dedupe_key.as_deref() == Some("github:label:acme/widgets#7:2026-01-02T03:04:05Z")
        })
        .count();
    assert_eq!(skipped, 1);
    // GitHub does not tell when the label was put on: the delivery alone is enough.
    let unknown = delivery.replace("\"number\":7", "\"number\":8");
    github.deliver("d3", "issues", &unknown).await.unwrap();
    let keys: Vec<_> = lock(&line.book)
        .journal
        .iter()
        .filter_map(|r| r.dedupe_key.clone())
        .collect();
    assert!(
        keys.iter()
            .any(|key| key.starts_with("github:label:acme/widgets#8:")),
        "{keys:?}"
    );
    stage.home.stop().await.unwrap();
}

#[tokio::test]
async fn a_conflict_that_merges_cleanly_is_pushed_by_the_bot() {
    let world = world(vec![text_turn("noted")]).await;
    let World {
        stage,
        fake,
        github,
    } = &world;
    let root = fl_base::paths::real_path(&stage.profile).unwrap();
    let bare = root.join("remotes/acme/widgets.git");
    std::fs::create_dir_all(&bare).unwrap();
    git(&bare, &["init", "--bare", "-b", "main"]);
    let work = root.join("work");
    std::fs::create_dir_all(&work).unwrap();
    git(&work, &["init", "-b", "main"]);
    let commit = |file: &str| {
        std::fs::write(work.join(file), file).unwrap();
        git(&work, &["add", "-A"]);
        git(&work, &["commit", "-m", file]);
    };
    commit("a");
    git(&work, &["checkout", "-b", "feature"]);
    commit("b");
    git(&work, &["checkout", "main"]);
    commit("c");
    git(&work, &["push", &bare.to_string_lossy(), "main", "feature"]);
    let pull = json!({
        "number": 3, "title": "B", "state": "open", "user": { "login": "alice" },
        "html_url": format!("https://github.com/{REPO}/pull/3"), "mergeable_state": "dirty",
        "head": { "ref": "feature", "sha": "h", "repo": { "full_name": REPO } },
        "base": { "ref": "main", "sha": "b", "repo": { "full_name": REPO } },
    });
    quiet(fake);
    fake.on("GET", &path("/pulls"), 200, json!([pull]));
    fake.on("GET", &path("/pulls/3"), 200, pull.clone());
    github.poll().await.unwrap();
    let log = git(&bare, &["log", "-1", "--format=%an|%s", "feature"]);
    assert_eq!(log, "flecten-test[bot]|Merge main into feature");
    until("the line heard", || {
        stage.seen().contains("no longer merges cleanly")
    })
    .await;
    stage.home.stop().await.unwrap();
}

#[tokio::test]
async fn the_tool_refuses_what_it_must() {
    let world = world(Vec::new()).await;
    let World {
        stage,
        fake,
        github,
    } = &world;
    let line = stage.line();
    let run = async |read_only: bool, args: Value| {
        let tool = github.tool(&line.id, read_only);
        let context = fl_ports::testing::tool_context(Path::new(&stage.project));
        tool.execute(args, context)
            .await
            .map_err(|error| error.message)
    };
    let labels = json!({ "operation": "labels", "repo": REPO, "labels": ["x"], "number": 1 });
    assert_eq!(
        run(true, labels).await.unwrap_err(),
        "A watch only reads. Report what should be done."
    );
    assert_eq!(
        run(false, json!({ "operation": "push" }))
            .await
            .unwrap_err(),
        "push needs project, sandboxId, and branch."
    );
    let other = json!({ "operation": "issue", "repo": "other/repo", "number": 1 });
    assert_eq!(
        run(false, other).await.unwrap_err(),
        "You do not own other/repo on GitHub."
    );
    let walk = json!({ "operation": "files", "repo": REPO, "path": "../../other" });
    let walked = run(false, walk).await.unwrap_err();
    assert!(walked.contains(". or .."), "{walked}");
    let found = json!({ "items": [
        issue(1, "bob", "Mine"),
        { "number": 2, "title": "Theirs", "state": "open", "user": null, "labels": [],
          "html_url": "https://github.com/other/repo/issues/2", "created_at": "2026-01-01T00:00:00Z" },
    ] });
    fake.on("GET", "/search/issues", 200, found);
    let search = json!({ "operation": "search", "repo": REPO, "query": "repo:other/repo x" });
    let output = run(true, search).await.unwrap().output;
    assert!(
        output.contains("Mine") && !output.contains("Theirs"),
        "{output}"
    );
    stage.home.stop().await.unwrap();
}
