use std::process::Command;
use std::time::Duration;

use serde_json::{Value, json};

use crate::provider::{Turn, serve};
use crate::support::{CHAT, Home};

fn git(home: &Home, args: &[&str]) {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(&home.project)
        .args(args)
        .env("HOME", &*home.dir);
    for role in ["AUTHOR", "COMMITTER"] {
        command
            .env(format!("GIT_{role}_NAME"), "t")
            .env(format!("GIT_{role}_EMAIL"), "t@t.test");
    }
    assert!(command.output().unwrap().status.success(), "git {args:?}");
}

/// Makes the project a repository with one commit.
pub fn repository(home: &Home) {
    git(home, &["init", "-q"]);
    std::fs::write(home.project.join("a.txt"), "a\n").unwrap();
    git(home, &["add", "."]);
    git(home, &["commit", "-qm", "first"]);
}

#[tokio::test]
async fn a_chat_moves_into_a_copy_and_back() {
    let write = Turn::Tool(
        "write",
        json!({ "path": "new.txt", "content": "from the copy\n" }),
    );
    let turns = vec![Turn::Text("Looked."), write, Turn::Text("Wrote.")];
    let home = Home::new(&serve(turns).await);
    repository(&home);

    let mut sidecar = home.start();
    sidecar.get(json!({ "type": "trust.accept" })).await;
    sidecar
        .send(json!({ "type": "run", "prompt": "Look", "sessionId": CHAT }))
        .await;
    sidecar.of("session.finished").await;

    let entered = sidecar
        .get(json!({ "type": "sandboxes.enter", "sessionId": CHAT }))
        .await;
    let listed = sidecar.get(json!({ "type": "sandboxes.list" })).await;
    let sandboxes: &Vec<Value> = listed["sandboxes"].as_array().unwrap();
    assert_eq!(sandboxes.len(), 1, "{entered} {listed}");
    let id = sandboxes[0]["id"].as_str().unwrap().to_owned();
    // The chat can still be busy right after its answer. It moves then without another message.
    if entered["when"] == "next_turn" {
        tokio::time::sleep(Duration::from_millis(1500)).await;
    }

    sidecar
        .send(json!({ "type": "run", "prompt": "Write", "sessionId": CHAT }))
        .await;
    sidecar.of("session.finished").await;
    assert!(
        !home.project.join("new.txt").exists(),
        "the project stays as it was"
    );
    sidecar
        .get(json!({ "type": "sandboxes.apply", "id": id }))
        .await;
    let text = std::fs::read_to_string(home.project.join("new.txt")).unwrap();
    assert_eq!(text, "from the copy\n");
    sidecar.end().await;
}

const BUILDER: &str = "---
name: builder
description: Builds what is asked
allowed-tools: [read, write]
permissions:
  - action: write
    policy: allow
budget:
  maxTurns: 5
  maxTokens: 100000
isolation: worktree
---
Build what is asked.
";

#[tokio::test]
async fn an_isolated_subagent_works_in_a_copy_and_says_where_its_work_is() {
    let end = || Turn::Text("<summary>Delegated.</summary>");
    let task = || {
        Turn::Tool(
            "task",
            json!({ "agent": "builder", "prompt": "Write notes.txt and report." }),
        )
    };
    let write = Turn::Tool(
        "write",
        json!({ "path": "notes.txt", "content": "from the subagent\n" }),
    );
    let turns = vec![
        task(),
        write,
        Turn::Text(r#"{"summary":"Wrote notes."}"#),
        end(),
        task(),
        end(),
    ];
    let provider = serve(turns).await;
    let home = Home::new(&provider);
    let agents = home.dir.join(".flecten/agents");
    std::fs::create_dir_all(&agents).unwrap();
    std::fs::write(agents.join("builder.md"), BUILDER).unwrap();
    repository(&home);
    let report = |request: Value| {
        let messages = request["messages"].as_array().unwrap().clone();
        let told = messages
            .iter()
            .rfind(|message| message["role"] == "tool")
            .unwrap();
        told["content"].as_str().unwrap().to_owned()
    };
    let mut sidecar = home.start();
    sidecar.get(json!({ "type": "trust.accept" })).await;
    sidecar.run(CHAT, "delegate").await;
    let told = report(provider.last());
    let parts = [
        "Wrote notes.",
        "Sandbox sb_",
        "1 file(s) changed (+1 -0), 1 commit(s)",
        "git merge --squash flecten/sb_",
    ];
    for part in parts {
        assert!(told.contains(part), "{part} is not in {told}");
    }
    let asked = provider.requests.lock().unwrap()[1].to_string();
    assert!(asked.contains("isolated git worktree of the project"));
    assert!(!home.project.join("notes.txt").exists());
    let listed = sidecar.get(json!({ "type": "sandboxes.list" })).await;
    let sandbox = &listed["sandboxes"][0];
    assert_eq!(
        (&sandbox["state"], &sandbox["owner"]["kind"]),
        (&json!("finished"), &json!("subagent"))
    );
    assert_eq!(sandbox["owner"]["label"], "builder");
    let status = &sandbox["status"];
    assert_eq!(
        [&status["dirty"], &status["commits"], &status["files"]],
        [0, 1, 1]
    );
    let copy = std::path::Path::new(sandbox["path"].as_str().unwrap());
    assert_eq!(
        std::fs::read_to_string(copy.join("notes.txt")).unwrap(),
        "from the subagent\n"
    );
    let id = &sandbox["id"];
    let applied = sidecar
        .get(json!({ "type": "sandboxes.apply", "id": id }))
        .await;
    assert_eq!(
        (&applied["apply"]["applied"], &applied["apply"]["files"]),
        (&json!(true), &json!(1))
    );
    assert!(home.project.join("notes.txt").exists());
    let removed = sidecar
        .get(json!({ "type": "sandboxes.remove", "id": id }))
        .await;
    assert_eq!(removed["removed"], true);
    assert!(!copy.exists());
    let nameless = sidecar.ask(json!({ "type": "sandboxes.remove" })).await;
    assert!(
        nameless["error"].as_str().unwrap().contains("id"),
        "{nameless}"
    );

    // Without a repository there is no copy to work in, so no model is asked.
    std::fs::remove_dir_all(home.project.join(".git")).unwrap();
    // The folder of the build is inside a repository, which must not be found instead.
    std::fs::write(home.project.join(".git"), "gitdir: nowhere\n").unwrap();
    let before = provider.requests.lock().unwrap().len();
    sidecar.run("s_plain", "delegate").await;
    assert!(report(provider.last()).contains("not inside a git repository"));
    assert_eq!(provider.requests.lock().unwrap().len(), before + 2);
    sidecar.end().await;
}
