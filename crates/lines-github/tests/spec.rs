//! A merge that needs a task, and what the channel forgets.

use std::future::{Ready, ready};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use fl_base::time;
use fl_ports::GitHubChannel;
use fl_ports::testing::{text_turn, tool_context};
use fl_proto_services::lines::{LinesTask, LinesTaskState};
use serde_json::{Value, json};

use crate::fake::{REPO, issue};
use crate::flows::{World, git, path, quiet, world, world_with};
use crate::operations::asking;
use crate::support::{lock, until};

fn saved(profile: &Path) -> Value {
    let root = fl_base::paths::real_path(profile).unwrap();
    let text = std::fs::read_to_string(root.join("lines/github.json")).unwrap();
    serde_json::from_str(&text).unwrap()
}

/// Sandboxes as the daemon of the project makes them: a worktree at the commit asked for.
fn sandboxes(
    project: &Path,
    folder: PathBuf,
) -> impl Fn(Value) -> Ready<Value> + Send + Sync + use<> {
    let project = project.to_owned();
    let made = Mutex::new(Value::Null);
    move |command| {
        let mut made = lock(&made);
        ready(match command["type"].as_str() {
            Some("sandboxes.create") => {
                let base = command["base"].as_str().unwrap();
                let at = folder.to_string_lossy().into_owned();
                git(&project, &["worktree", "add", "-b", "box", &at, base]);
                let common = project.join(".git").to_string_lossy().into_owned();
                *made = json!({ "id": "box", "path": at, "branch": "box", "base": base,
                    "repo": project, "commonDir": common });
                json!({ "ok": true, "sandbox": *made, "sessionId": "s_box" })
            }
            Some("sandboxes.list") => json!({ "ok": true, "sandboxes": [*made] }),
            _ => json!({ "ok": true }),
        })
    }
}

#[tokio::test]
async fn a_conflict_is_resolved_in_a_sandbox_and_pushed_as_a_merge_commit() {
    let world = world(vec![text_turn("noted"), text_turn("noted")]).await;
    let World {
        stage,
        fake,
        github,
    } = &world;
    let root = fl_base::paths::real_path(&stage.profile).unwrap();
    let bare = root.join("remotes/acme/widgets.git");
    std::fs::create_dir_all(&bare).unwrap();
    git(&bare, &["init", "--bare", "-b", "main"]);
    let project = Path::new(&stage.project);
    let commit = |folder: &Path, text: &str| {
        std::fs::write(folder.join("a.txt"), text).unwrap();
        git(folder, &["add", "-A"]);
        git(folder, &["commit", "-m", "change"]);
    };
    commit(project, "base\n");
    git(project, &["checkout", "-b", "feature"]);
    commit(project, "FEATURE\n");
    git(project, &["checkout", "main"]);
    commit(project, "MAIN\n");
    git(
        project,
        &["push", &bare.to_string_lossy(), "main", "feature"],
    );
    let tip = |name: &str| git(&bare, &["rev-parse", name]);
    let (feature, main) = (tip("feature"), tip("main"));
    let pull = json!({
        "number": 3, "title": "B", "state": "open", "user": { "login": "alice" },
        "html_url": format!("https://github.com/{REPO}/pull/3"), "mergeable_state": "dirty",
        "head": { "ref": "feature", "sha": feature, "repo": { "full_name": REPO } },
        "base": { "ref": "main", "sha": main, "repo": { "full_name": REPO } },
    });
    quiet(fake);
    fake.on("GET", &path("/pulls"), 200, json!([pull]));
    fake.on("GET", &path("/pulls/3"), 200, pull.clone());
    let before = git(project, &["status", "--porcelain", "--branch"]);

    let checkout = root.join("box");
    let answers = sandboxes(project, checkout.clone());
    stage.daemon.answers(answers);
    *lock(&stage.daemon.open) = vec![stage.project.clone()];
    github.poll().await.unwrap();

    let merges = saved(&stage.profile)["merges"].clone();
    assert_eq!(merges["box"]["files"], json!(["a.txt"]));
    let markers = std::fs::read_to_string(checkout.join("a.txt")).unwrap();
    assert!(markers.contains("<<<<<<<"), "{markers}");
    until("the line heard", || stage.seen().contains("in sandbox box")).await;
    lock(&stage.line().book).tasks[0].state = LinesTaskState::Finished;
    let line = stage.line();
    let push = async || {
        let tool = github.tool(&line.id, false);
        let args = json!({ "operation": "push", "repo": REPO, "project": stage.project,
            "sandboxId": "box" });
        let done = tool.execute(args, tool_context(project)).await;
        done.map(|result| result.output)
            .map_err(|error| error.message)
    };
    let refused = push().await.unwrap_err();
    assert!(refused.contains("no changes"), "{refused}");
    std::fs::write(checkout.join("note.txt"), "unrelated\n").unwrap();
    let refused = push().await.unwrap_err();
    assert!(refused.contains("still has conflict markers"), "{refused}");
    std::fs::write(checkout.join("a.txt"), "BOTH\n").unwrap();
    push().await.unwrap();
    let parents = git(&bare, &["log", "-1", "--format=%P", "feature"]);
    assert_eq!(parents, format!("{feature} {main}"));
    assert_eq!(git(&bare, &["show", "feature:a.txt"]), "BOTH");
    assert_eq!(saved(&stage.profile)["merges"], json!({}));
    assert_eq!(git(project, &["status", "--porcelain", "--branch"]), before);
    stage.home.stop().await.unwrap();
}

#[tokio::test]
async fn a_removed_label_stops_its_task_and_old_records_are_forgotten() {
    let now = time::now_ms();
    let ago = |days: i64| now - days * 86_400_000;
    let comment = |updated: Option<i64>| json!({ "lineId": "lines", "updatedAt": updated });
    let comments = json!({ "a#1": comment(Some(ago(91))), "a#2": comment(Some(ago(89))),
        "a#3": comment(None) });
    let world = world_with(Vec::new(), now, |project| {
        let bind = |number: i64| json!({ "repo": REPO, "number": number, "lineId": "lines" });
        let binds: serde_json::Map<String, Value> = [
            (9, "s_running"),
            (10, "s_recent"),
            (10, "s_old"),
            (10, "s_gone"),
        ]
        .map(|(number, session)| (format!("{project}/{session}"), bind(number)))
        .into_iter()
        .collect();
        json!({ "comments": comments, "binds": binds })
    })
    .await;
    let World {
        stage,
        fake,
        github,
    } = &world;
    quiet(fake);
    let line = stage.line();
    for (session, state, days) in [
        ("s_running", "running", 30),
        ("s_recent", "finished", 6),
        ("s_old", "finished", 8),
    ] {
        let at = time::iso(ago(days));
        let task: LinesTask = serde_json::from_value(json!({
            "project": stage.project, "sessionId": session, "title": session, "state": state,
            "startedAt": at, "updatedAt": at,
        }))
        .unwrap();
        lock(&line.book).tasks.push(task);
    }
    github.poll().await.unwrap();
    let kept = saved(&stage.profile);
    let keys = |name: &str| -> Vec<String> {
        let map = kept[name].as_object().unwrap();
        map.keys()
            .map(|key| key.rsplit('/').next().unwrap().to_owned())
            .collect()
    };
    assert_eq!(keys("binds"), ["s_running", "s_recent"]);
    assert_eq!(keys("comments"), ["a#2", "a#3"]);

    let unlabelled = json!({
        "action": "unlabeled", "label": { "name": "flecten" }, "issue": issue(9, "bob", "Parser"),
        "sender": { "login": "alice" }, "repository": { "full_name": REPO },
    });
    github
        .deliver("l1", "issues", &unlabelled.to_string())
        .await
        .unwrap();
    let stopped: Vec<Value> = stage
        .daemon
        .commands()
        .into_iter()
        .filter(|command| command["type"] == "stop")
        .collect();
    assert_eq!(stopped.len(), 1, "{stopped:?}");
    assert_eq!(stopped[0]["sessionId"], "s_running");
    stage.home.stop().await.unwrap();
}

#[tokio::test]
async fn a_finished_sandbox_becomes_a_draft_pull_request_on_a_branch_of_its_own() {
    let world = world(Vec::new()).await;
    let World {
        stage,
        fake,
        github,
    } = &world;
    let root = fl_base::paths::real_path(&stage.profile).unwrap();
    let bare = root.join("remotes/acme/widgets.git");
    std::fs::create_dir_all(&bare).unwrap();
    git(&bare, &["init", "--bare", "-b", "main"]);
    let project = Path::new(&stage.project);
    std::fs::write(project.join("a.txt"), "one\n").unwrap();
    git(project, &["add", "-A"]);
    git(project, &["commit", "-m", "base"]);
    git(project, &["push", &bare.to_string_lossy(), "main"]);
    let checkout = root.join("box");
    let answers = sandboxes(project, checkout.clone());
    let base = git(project, &["rev-parse", "HEAD"]);
    drop(answers(json!({ "type": "sandboxes.create", "base": base })));
    stage.daemon.answers(answers);
    *lock(&stage.daemon.open) = vec![stage.project.clone()];
    let at = time::iso(time::now_ms());
    let task: LinesTask = serde_json::from_value(json!({
        "project": stage.project, "sessionId": "s_box", "title": "Add b", "state": "finished",
        "sandboxId": "box", "startedAt": at, "updatedAt": at,
    }))
    .unwrap();
    lock(&stage.line().book).tasks.push(task);
    std::fs::write(checkout.join("b.txt"), "two\n").unwrap();
    let made =
        json!({ "id": 1, "number": 12, "html_url": format!("https://github.com/{REPO}/pull/12") });
    fake.on("POST", &path("/pulls"), 201, made);

    let line = stage.line();
    let tool = github.tool(&line.id, false);
    let args = json!({ "operation": "open_pr", "repo": REPO, "project": stage.project,
        "sandboxId": "box", "title": "Add b", "body": "Because.", "closes": 9 });
    let (context, _) = asking(project);
    tool.execute(args, context).await.unwrap();

    let sent = fake.sent("POST", &path("/pulls")).remove(0);
    let branch = sent["head"].as_str().unwrap().to_owned();
    assert!(
        branch.starts_with(&format!("flecten/{}/add-b-", line.id)),
        "{branch}"
    );
    assert_eq!(
        (&sent["base"], &sent["draft"], &sent["body"]),
        (
            &json!("main"),
            &json!(true),
            &json!("Because.\n\nCloses #9")
        )
    );
    assert_eq!(git(&bare, &["show", &format!("{branch}:b.txt")]), "two");
    stage.home.stop().await.unwrap();
}
