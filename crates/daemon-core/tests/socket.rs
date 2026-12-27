use std::time::Duration;

use fl_base::testing::temp_dir;
use serde_json::{Value, json};
use tokio::time::sleep;

use crate::support::{Daemon, EPOCH, Setup, daemon};
use crate::ws::{connect, open};

async fn workspace() -> (Daemon, String, fl_base::testing::TempDir) {
    let daemon = daemon(Setup::default()).await;
    let folder = temp_dir();
    let id = daemon.running(folder.to_str().unwrap()).await.id;
    (daemon, id, folder)
}

fn emit(text: &str, count: u32) -> Value {
    json!({ "type": "status", "fake": "emit", "text": text, "count": count })
}

fn asked(mut command: Value, id: &str) -> Value {
    command["requestId"] = id.into();
    command
}

#[tokio::test]
async fn accepts_the_token_as_a_header_or_a_subprotocol_and_never_echoes_it() {
    let (daemon, id, _folder) = workspace().await;
    let path = format!("/v1/workspaces/{id}/socket");
    let address = daemon.server.address();
    let agreed = open(&daemon, &id, "").await;
    assert_eq!(
        agreed.response.headers()["sec-websocket-protocol"],
        "flecten.v1"
    );

    let bearer = format!("Bearer {}", daemon.token);
    let plain = connect(address, &path, &[("authorization", &bearer)])
        .await
        .unwrap();
    assert!(
        !plain
            .response
            .headers()
            .contains_key("sec-websocket-protocol")
    );
    let wrong = format!("Bearer {}", "0".repeat(64));
    assert_eq!(
        connect(address, &path, &[("authorization", &wrong)])
            .await
            .err(),
        Some(401)
    );
    let named = format!("{path}?client=not%20valid");
    assert_eq!(
        connect(address, &named, &[("authorization", &bearer)])
            .await
            .err(),
        Some(422)
    );
}

#[tokio::test]
async fn sends_a_reply_to_the_client_that_asked_and_events_to_everyone_in_cursor_order() {
    let (daemon, id, _folder) = workspace().await;
    let mut a = open(&daemon, &id, "?client=client-a").await;
    let mut b = open(&daemon, &id, "?client=client-b").await;
    a.send(asked(emit("x", 2), "r1")).await;
    a.answer("r1").await;
    b.send(asked(emit("y", 1), "r2")).await;
    b.answer("r2").await;
    a.message("y-0", |message| message["text"] == "y-0").await;
    assert_eq!(a.seen(), ["x-0", "x-1", "r1", "y-0"]);
    assert_eq!(b.seen(), ["x-0", "x-1", "y-0", "r2"]);
    let cursors: Vec<_> = a.frames()[1..]
        .iter()
        .map(|frame| frame["cursor"].as_u64().unwrap())
        .collect();
    assert_eq!(cursors, [2, 3, 4, 5]);
}

#[tokio::test]
async fn replays_what_a_dropped_client_missed_its_own_reply_included() {
    let (daemon, id, _folder) = workspace().await;
    let mut first = open(&daemon, &id, "?client=client-a").await;
    first.send(asked(emit("before", 1), "r0")).await;
    let last = first
        .frame("r0", |message| message["requestId"] == "r0")
        .await;
    first
        .send(json!({ "type": "status", "requestId": "late", "delayMs": 150 }))
        .await;
    // The daemon has read the command once it answers a later one.
    first
        .send(json!({ "type": "nope", "requestId": "read" }))
        .await;
    first.answer("read").await;
    first.close(4000).await;
    daemon.send(&id, emit("missed", 2)).await.unwrap();

    let after = format!("after={EPOCH}-{}", last["cursor"]);
    let mut back = open(&daemon, &id, &format!("?client=client-a&{after}")).await;
    assert_eq!(back.hello()["resumed"], true);
    back.message("missed-1", |message| message["text"] == "missed-1")
        .await;
    assert_eq!(back.seen(), ["read", "late", "missed-0", "missed-1"]);

    let mut stranger = open(&daemon, &id, &format!("?client=client-b&{after}")).await;
    stranger
        .message("missed-1", |message| message["text"] == "missed-1")
        .await;
    assert_eq!(stranger.seen(), ["missed-0", "missed-1"]);
}

#[tokio::test]
async fn stays_open_after_a_frame_it_cannot_read_and_refuses_what_it_cannot_run() {
    let (daemon, id, _folder) = workspace().await;
    let mut socket = open(&daemon, &id, "?client=client-a").await;
    let other = open(&daemon, &id, "?client=client-b").await;
    socket.send_text("not json").await;
    let invalid = socket
        .frame("an error", |message| message["type"] == "stream.error")
        .await;
    assert_eq!(
        invalid,
        json!({ "message": {
            "type": "stream.error", "code": "invalid_frame",
            "message": "expected a JSON text frame {\"command\":{...}}",
        } })
    );
    socket
        .send_binary(b"{\"command\":{\"type\":\"status\"}}")
        .await;
    socket.send_text("[]").await;

    socket
        .send(json!({ "type": "no.such.command", "requestId": "bad" }))
        .await;
    assert_eq!(
        socket.answer("bad").await,
        json!({
            "type": "response", "requestId": "bad", "ok": false,
            "error": "unknown command: no.such.command",
        })
    );
    let errors = socket
        .frames()
        .iter()
        .filter(|one| one["message"]["type"] == "stream.error")
        .count();
    assert_eq!(errors, 3);
    socket.send_text(r#"{"command":null}"#).await;
    let refused = socket
        .message("invalid input", |message| {
            message["code"] == "invalid_input"
        })
        .await;
    assert_eq!(refused["message"], "command must be an object");

    socket
        .send(json!({ "type": "status", "requestId": "twice", "delayMs": 150 }))
        .await;
    // Sent again after a lost network: it is still at work, so nobody hears of it.
    let again = json!({ "command": { "type": "status", "requestId": "twice" }, "again": true });
    socket.send_text(&again.to_string()).await;
    socket
        .send(json!({ "type": "status", "requestId": "twice" }))
        .await;
    let refused = socket.answer("twice").await;
    assert_eq!(
        (&refused["ok"], &refused["error"]),
        (&json!(false), &json!("requestId is already in flight"))
    );
    socket
        .send(json!({ "type": "status", "requestId": "still-works" }))
        .await;
    assert_eq!(socket.answer("still-works").await["ok"], true);
    // Nor once it was answered: the reply is on the stream already.
    let done =
        json!({ "command": { "type": "status", "requestId": "still-works" }, "again": true });
    socket.send_text(&done.to_string()).await;
    socket
        .send(json!({ "type": "status", "requestId": "last" }))
        .await;
    assert_eq!(socket.answer("last").await["ok"], true);
    let answers = socket.seen();
    assert_eq!(
        answers.iter().filter(|name| *name == "still-works").count(),
        1
    );
    assert_eq!(
        socket.seen().iter().filter(|name| *name == "twice").count(),
        2
    );
    assert_eq!(other.seen(), Vec::<String>::new());
}

#[tokio::test]
async fn a_picture_of_the_browser_is_sent_once_and_its_state_is_kept() {
    let (daemon, id, _folder) = workspace().await;
    let mut socket = open(&daemon, &id, "").await;
    let event = |event: Value| {
        let message = json!({ "type": "browser.event", "event": event });
        json!({ "type": "status", "fake": "write", "message": message })
    };
    for sent in [
        json!({ "kind": "frame", "data": "picture" }),
        json!({ "kind": "state", "state": {} }),
    ] {
        daemon.send(&id, event(sent)).await.unwrap();
    }
    let kind = |kind: &'static str| move |message: &Value| message["event"]["kind"] == kind;
    socket.message("the picture", kind("frame")).await;
    socket.message("the state", kind("state")).await;
    let mut late = open(&daemon, &id, &format!("?after={EPOCH}-0")).await;
    late.message("the state", kind("state")).await;
    let events = late
        .seen()
        .iter()
        .filter(|kind| **kind == "browser.event")
        .count();
    assert_eq!(events, 1);
}

#[tokio::test]
async fn a_live_line_has_no_cursor_and_is_not_replayed() {
    let (daemon, id, _folder) = workspace().await;
    let mut socket = open(&daemon, &id, "").await;
    let workspace = daemon.registry.get(&id).unwrap();
    workspace.live(r#"{"type":"meter","text":"one"}"#, true);
    socket
        .message("one", |message| message["text"] == "one")
        .await;
    workspace.live(r#"{"type":"step","text":"two"}"#, false);
    let frame = socket
        .frame("two", |message| message["text"] == "two")
        .await;
    assert_eq!(
        frame,
        json!({ "message": { "type": "step", "text": "two" } })
    );
    let late = open(&daemon, &id, &format!("?after={EPOCH}-0")).await;
    assert_eq!(late.seen(), ["status"]);
}

#[tokio::test]
async fn the_close_code_says_whether_the_workspace_comes_back() {
    let (daemon, id, folder) = workspace().await;
    let mut closed = open(&daemon, &id, "").await;
    daemon.client.close(&id).await.unwrap();
    assert_eq!(closed.closed().await, 1001);

    let id = daemon.running(folder.to_str().unwrap()).await.id;
    let mut restarted = open(&daemon, &id, "").await;
    daemon.client.restart().await.unwrap();
    assert_eq!(restarted.closed().await, 1012);
}

#[tokio::test]
async fn a_client_that_does_not_read_is_cut_off_and_the_others_go_on() {
    let (daemon, id, _folder) = workspace().await;
    let workspace = daemon.registry.get(&id).unwrap();
    // Opened by hand: this one never reads.
    let stuck = tokio::net::TcpStream::connect(daemon.server.address())
        .await
        .unwrap();
    let request = format!(
        "GET /v1/workspaces/{id}/socket HTTP/1.1\r\nhost: {}\r\nauthorization: Bearer {}\r\n\
         connection: Upgrade\r\nupgrade: websocket\r\nsec-websocket-version: 13\r\n\
         sec-websocket-key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n",
        daemon.server.address(),
        daemon.token,
    );
    stuck.writable().await.unwrap();
    assert_eq!(stuck.try_write(request.as_bytes()).unwrap(), request.len());
    crate::support::until("the stuck client is attached", || {
        workspace.info().clients == 1
    })
    .await;
    let mut other = open(&daemon, &id, "").await;
    let line = json!({ "type": "message.delta", "text": "x".repeat(4 * 1024 * 1024) }).to_string();
    for _ in 0..16 {
        workspace.live(&line, false);
        sleep(Duration::from_millis(20)).await;
    }
    crate::support::until("the stuck client is gone", || workspace.info().clients == 1).await;
    other
        .send(json!({ "type": "status", "requestId": "here" }))
        .await;
    assert_eq!(other.answer("here").await["ok"], true);
}
