//! Subagents in the real process: what they are told, and that they are never freer than their chat.

use std::sync::Mutex;

use serde_json::{Value, json};

use crate::provider::{Turn, answer, serve};
use crate::support::{CHAT, Home};

const REPORT: &str =
    r#"{"summary":"Verified","files":[],"findings":["port is 8080"],"openQuestions":[]}"#;

const END: Turn = Turn::Text("<summary>Ready</summary>");

/// A kind that may write as far as its own file says.
const WRITER: &str = "---
name: writer
description: Writes one file
allowed-tools: [write, bash]
permissions:
  - action: write
    policy: allow
  - action: shell
    policy: allow
---
Write then return JSON.
";

fn names(request: &Value) -> Vec<&str> {
    let tools = request["tools"].as_array().unwrap().iter();
    tools
        .map(|tool| tool["function"]["name"].as_str().unwrap())
        .collect()
}

fn with_writer(home: &Home) {
    let agents = home.dir.join(".flecten/agents");
    std::fs::create_dir_all(&agents).unwrap();
    std::fs::write(agents.join("writer.md"), WRITER).unwrap();
}

#[tokio::test]
async fn a_subagent_knows_the_rules_of_the_project_and_talks_with_its_parent() {
    let task = |args: Value| Turn::Tool("task", args);
    let parent = Mutex::new(vec![
        END,
        task(json!({ "operation": "wait", "id": "Milo" })),
        task(json!({ "operation": "send", "id": "Milo", "message": "Inspect source.ts" })),
        task(json!({ "agent": "explore", "prompt": "Find the port in entry.ts" })),
    ]);
    let talk = |args: Value| Turn::Tool("agent_chat", args);
    let child = Mutex::new(vec![
        Turn::Text(REPORT),
        Turn::Tool("read", json!({ "path": "entry.ts" })),
        talk(json!({ "operation": "receive", "timeoutMs": 1500 })),
        talk(json!({ "operation": "send", "id": "parent", "message": "Which file?" })),
    ]);
    let provider = answer(move |request| {
        let turns = if names(request).contains(&"task") {
            &parent
        } else {
            &child
        };
        turns.lock().unwrap().pop().unwrap_or(Turn::Text("Done."))
    })
    .await;
    let home = Home::new(&provider);
    let rules = "# Rules\nPreserve the project-specific public API.";
    std::fs::write(home.project.join("AGENTS.md"), rules).unwrap();
    std::fs::write(home.project.join("entry.ts"), "export const port = 8080;\n").unwrap();
    let mut sidecar = home.start();
    sidecar.get(json!({ "type": "trust.accept" })).await;
    sidecar.run(CHAT, "Delegate").await;

    let requests = provider.requests.lock().unwrap().clone();
    let (own, theirs): (Vec<_>, Vec<_>) = requests
        .iter()
        .partition(|request| names(request).contains(&"task"));
    let system = theirs[0]["messages"][0]["content"].as_str().unwrap();
    for part in [
        "Name: Milo",
        "# Explore role",
        "\"openQuestions\"",
        "project-specific public API.",
    ] {
        assert!(system.contains(part), "{part} is not in {system}");
    }
    assert!(!system.contains("## HTML summary"));
    let tools = names(theirs[0]);
    assert!(
        tools.contains(&"agent_chat") && tools.contains(&"read"),
        "{tools:?}"
    );
    assert!(
        !tools.contains(&"write") && !tools.contains(&"bash"),
        "{tools:?}"
    );
    let last = theirs.last().unwrap()["messages"].to_string();
    assert!(
        last.contains("Inspect source.ts") && last.contains("8080"),
        "{last}"
    );
    assert!(own[1]["messages"].to_string().contains("Which file?"));
    assert!(
        own.last().unwrap()["messages"]
            .to_string()
            .contains("port is 8080")
    );
    sidecar.end().await;
}

#[tokio::test]
async fn a_subagent_is_never_freer_than_its_chat() {
    for policy in ["deny", "ask"] {
        let write = Turn::Tool("write", json!({ "path": "no.txt", "content": "x" }));
        let provider = serve(vec![
            Turn::Tool(
                "task",
                json!({ "agent": "writer", "prompt": "Write no.txt" }),
            ),
            write,
            Turn::Text(r#"{"summary":"Restricted"}"#),
            END,
        ])
        .await;
        let home = Home::with(&provider, |config| {
            config["permissions"]["write"] = json!(policy)
        });
        with_writer(&home);
        let mut sidecar = home.start();
        sidecar.get(json!({ "type": "trust.accept" })).await;
        sidecar
            .send(json!({ "type": "run", "prompt": "Delegate", "sessionId": CHAT }))
            .await;
        if policy == "ask" {
            let asked = sidecar.of("approval.requested").await;
            let id = &asked["approval"]["id"];
            let no = json!({ "type": "approval.respond", "sessionId": CHAT, "id": id, "decision": "deny" });
            sidecar.send(no).await;
        }
        sidecar.finished(CHAT).await;
        assert!(!home.project.join("no.txt").exists(), "{policy}");
        let requests = provider.requests.lock().unwrap().clone();
        // A denied tool is not even offered; a refused call is told.
        if policy == "deny" {
            assert!(!names(&requests[1]).contains(&"write"));
        } else {
            let told = &requests[2]["messages"].as_array().unwrap().last().unwrap()["content"];
            assert!(told.as_str().unwrap().starts_with("Error: "), "{told}");
        }
        sidecar.end().await;
    }
}

#[tokio::test]
async fn a_subagent_works_as_long_as_it_needs() {
    let mut turns = vec![Turn::Tool(
        "task",
        json!({ "agent": "explore", "prompt": "Read all." }),
    )];
    for index in 0..19 {
        turns.push(Turn::Tool("read", json!({ "path": format!("{index}.ts") })));
    }
    turns.extend([Turn::Text(REPORT), END]);
    let provider = serve(turns).await;
    let home = Home::new(&provider);
    for index in 0..19 {
        std::fs::write(home.project.join(format!("{index}.ts")), "x\n").unwrap();
    }
    let mut sidecar = home.start();
    sidecar.get(json!({ "type": "trust.accept" })).await;
    sidecar.run(CHAT, "Delegate").await;
    assert!(
        provider.last()["messages"]
            .to_string()
            .contains("port is 8080")
    );
    assert_eq!(provider.requests.lock().unwrap().len(), 22);
    sidecar.end().await;
}

#[tokio::test]
async fn a_chat_in_a_copy_has_ports_of_its_own_and_its_subagents_work_there() {
    let print = if cfg!(windows) {
        r#""port=$env:PORT sandbox=$env:FLECTEN_SANDBOX" | Out-File -Encoding utf8 env.txt"#
    } else {
        "echo port=$PORT sandbox=$FLECTEN_SANDBOX > env.txt"
    };
    let provider = serve(vec![
        Turn::Tool("task", json!({ "agent": "writer", "prompt": "Write" })),
        Turn::Calls(vec![
            (
                "write",
                json!({ "path": "notes.txt", "content": "from the subagent\n" }),
            ),
            ("bash", json!({ "command": print })),
        ]),
        Turn::Text(r#"{"summary":"Wrote"}"#),
        END,
    ])
    .await;
    let home = Home::new(&provider);
    with_writer(&home);
    crate::sandboxes::repository(&home);
    let mut sidecar = home.start();
    sidecar.get(json!({ "type": "trust.accept" })).await;
    let bad = json!({ "type": "sandboxes.create", "base": "--force" });
    let refused = sidecar.ask(bad).await;
    assert!(
        refused["error"]
            .as_str()
            .unwrap()
            .contains("is not a commit"),
        "{refused}"
    );
    let listed = sidecar.get(json!({ "type": "sandboxes.list" })).await;
    assert_eq!(listed["sandboxes"], json!([]));

    let made = sidecar
        .get(json!({ "type": "sandboxes.create", "label": "Fix pagination" }))
        .await;
    let chat = made["sessionId"].as_str().unwrap().to_owned();
    let sandbox = &made["sandbox"];
    let copy = std::path::Path::new(sandbox["path"].as_str().unwrap()).to_owned();
    sidecar.run(&chat, "Delegate").await;
    let notes = std::fs::read_to_string(copy.join("notes.txt"));
    assert_eq!(notes.unwrap(), "from the subagent\n");
    let env = std::fs::read_to_string(copy.join("env.txt")).unwrap();
    let id = sandbox["id"].as_str().unwrap();
    assert_eq!(
        env.trim_start_matches('\u{feff}').trim(),
        format!("port={} sandbox={id}", sandbox["port"])
    );
    assert!(!home.project.join("notes.txt").exists());

    // It can be removed right after its chat worked; the chat then works in the project.
    let removed = sidecar
        .get(json!({ "type": "sandboxes.remove", "id": id, "force": true }))
        .await;
    assert_eq!(removed["removed"], true, "{removed}");
    assert!(!copy.exists());
    sidecar.end().await;
}
