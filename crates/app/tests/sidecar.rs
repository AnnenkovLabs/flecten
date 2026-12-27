use serde_json::{Value, json};

use crate::provider::{Turn, serve};
use crate::support::{CHAT, Home, Sidecar};

async fn run(sidecar: &mut Sidecar, prompt: &str) {
    sidecar
        .send(json!({ "type": "run", "prompt": prompt, "sessionId": CHAT }))
        .await;
}

fn chats(answer: &Value) -> Vec<&str> {
    let chats = answer["sessions"].as_array().unwrap();
    chats
        .iter()
        .filter_map(|chat| chat["id"].as_str())
        .collect()
}

#[tokio::test]
async fn answers_every_request_once_and_ends_with_its_input() {
    let home = Home::new(&serve(Vec::new()).await);
    let mut sidecar = home.start();
    // Commands that come before the project is open wait for it.
    sidecar
        .send(json!({ "type": "hello", "requestId": "early" }))
        .await;
    let status = sidecar.of("status").await;
    assert_eq!(status["cwd"], home.project.to_str().unwrap());
    assert_eq!(
        (&status["provider"], &status["running"]),
        (&json!("test"), &json!(false))
    );
    assert_eq!(status["sessions"], json!([]));
    assert!(status["telemetry"].is_object() && status.get("sessionId").is_none());
    let early = sidecar.next().await.unwrap();
    assert_eq!(
        early,
        json!({ "type": "response", "requestId": "early", "ok": true })
    );
    sidecar.of("status").await;

    sidecar.write("nonsense").await;
    let refused = sidecar.next().await.unwrap();
    assert_eq!(refused["message"], "command is not valid JSON");
    let refused = sidecar
        .ask(json!({ "type": "files.read", "path": "../../x" }))
        .await;
    assert_eq!(refused["ok"], false);
    let faults = [
        (
            json!({ "type": "access.set", "mode": "root" }),
            "mode: unknown variant `root`",
        ),
        (
            json!({ "type": "git.run", "action": "destroy" }),
            "action: unknown variant `destroy`",
        ),
    ];
    for (command, fault) in faults {
        let error = sidecar.ask(command).await["error"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(error.starts_with(fault), "{error}");
    }

    // Everyone who watches learns about new access, and only once.
    let full = sidecar
        .get(json!({ "type": "access.set", "mode": "full" }))
        .await;
    assert_eq!(full["info"]["accessMode"], "full");
    assert_eq!(sidecar.of("status").await["accessMode"], "full");
    let agent = sidecar
        .get(json!({ "type": "access.set", "mode": "agent" }))
        .await;
    assert_eq!(agent["info"]["accessMode"], "agent");
    let settings = sidecar.get(json!({ "type": "settings.get" })).await;
    assert_eq!(
        settings["settings"]["config"]["permissions"]["destructive"],
        "ask"
    );

    // A terminal opens with the shell of the user.
    let terminal = sidecar
        .get(json!({ "type": "ide.terminal", "action": "list" }))
        .await;
    let shell = &terminal["terminal"]["profiles"][0]["shell"];
    assert!(if cfg!(windows) {
        shell.is_string()
    } else {
        shell == "/bin/sh"
    });
    sidecar.end().await;
}

#[tokio::test]
async fn a_run_works_with_tools_and_is_kept_for_the_next_process() {
    let read = Turn::Tool("read", json!({ "path": "a.txt" }));
    let provider = serve(vec![read, Turn::Text("It says hi.")]).await;
    let home = Home::new(&provider);
    std::fs::write(home.project.join("a.txt"), "hi there").unwrap();
    let mut sidecar = home.start();
    sidecar.get(json!({ "type": "trust.accept" })).await;
    run(&mut sidecar, "Read a.txt").await;
    let result = sidecar.of("tool.finished").await["result"].clone();
    assert!(result["output"].as_str().unwrap().contains("hi there"));
    let finished = sidecar.of("session.finished").await;
    assert_eq!(finished["result"]["stopReason"], "end");
    let request = provider.requests.lock().unwrap()[0].clone();
    assert!(request["tools"].as_array().unwrap().len() > 20);
    sidecar.end().await;

    let mut sidecar = home.start();
    let listed = sidecar.get(json!({ "type": "sessions.list" })).await;
    assert_eq!(chats(&listed), [CHAT]);
    let question = json!({ "type": "status", "forRestart": true, "syncSessions": true });
    let answer = sidecar.get(question).await;
    assert_eq!(
        (&answer["restartable"], &answer["scheduled"]),
        (&json!(true), &json!(false))
    );
    sidecar.end().await;
}

#[tokio::test]
async fn a_working_chat_keeps_the_process_from_a_restart_and_stops_on_demand() {
    let provider = serve(vec![Turn::Silence]).await;
    let home = Home::new(&provider);
    let mut sidecar = home.start();
    run(&mut sidecar, "Wait").await;
    sidecar.of("turn.started").await;
    let answer = sidecar
        .get(json!({ "type": "status", "forRestart": true }))
        .await;
    assert_eq!(answer["restartable"], false);
    assert_eq!(
        answer["work"],
        json!({ "chats": 1, "tasks": 0, "terminals": 0 })
    );
    // The run may end before the answer to the request.
    sidecar
        .send(json!({ "type": "stop", "sessionId": CHAT }))
        .await;
    let finished = sidecar.of("session.finished").await;
    assert_eq!(finished["result"]["stopReason"], "stopped");
    sidecar.end().await;
}

#[tokio::test]
async fn a_second_process_shares_the_project_and_takes_over() {
    let provider = serve(vec![Turn::Text("Hello.")]).await;
    let home = Home::new(&provider);
    let mut first = home.start();
    first.of("status").await;
    let mut second = home.start();
    // It is greeted with the state of the first one.
    second.of("status").await;
    run(&mut second, "Hi").await;
    assert_eq!(first.of("session.finished").await["sessionId"], CHAT);
    second.of("session.finished").await;
    let listed = second.get(json!({ "type": "sessions.list" })).await;
    assert_eq!(chats(&listed), [CHAT]);

    first.end().await;
    second.of("status").await;
    let listed = second.get(json!({ "type": "sessions.list" })).await;
    assert_eq!(chats(&listed), [CHAT]);
    second.end().await;
}

#[cfg(unix)]
#[tokio::test]
async fn a_killed_run_is_taken_up_by_the_next_process() {
    let provider = serve(vec![Turn::Silence]).await;
    let home = Home::new(&provider);
    let mut sidecar = home.start();
    sidecar.get(json!({ "type": "trust.accept" })).await;
    run(&mut sidecar, "Do something long").await;
    sidecar.of("turn.started").await;
    sidecar.child.kill().await.unwrap();

    let mut sidecar = home.start();
    let found = sidecar.of("sessions.interrupted").await;
    assert_eq!(found["interrupted"].as_array().unwrap().len(), 1);
    sidecar.end().await;
}

#[cfg(unix)]
#[tokio::test]
async fn a_signal_ends_it_in_order() {
    let home = Home::new(&serve(Vec::new()).await);
    let mut sidecar = home.start();
    sidecar.of("status").await;
    let id = sidecar.child.id().unwrap().to_string();
    let sent = std::process::Command::new("kill")
        .args(["-TERM", &id])
        .status()
        .unwrap();
    assert!(sent.success());
    while sidecar.next().await.is_some() {}
    assert!(sidecar.child.wait().await.unwrap().success());
}

#[tokio::test]
async fn a_start_that_fails_says_why() {
    let home = Home::new(&serve(Vec::new()).await);
    std::fs::write(home.dir.join("config.json"), "{ not json").unwrap();
    let mut sidecar = home.start();
    let error = sidecar.next().await.unwrap();
    assert_eq!(
        (&error["type"], &error["code"]),
        (&json!("error"), &json!("startup_failed"))
    );
    assert!(sidecar.next().await.is_none());
    assert_eq!(sidecar.child.wait().await.unwrap().code(), Some(1));
}
