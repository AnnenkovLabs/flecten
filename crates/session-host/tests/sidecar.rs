use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::codes::PROJECT_LOCKED;
use fl_base::fs::LockHolder;
use fl_base::paths::project_paths;
use fl_base::testing::temp_dir;
use fl_session_host::{
    Acquired, AttachedForwarder, BrokerOptions, ForwarderOptions, InputLine, LineReader,
    MAX_IPC_LINE_BYTES, SidecarBroker, acquire_or_attach, connect_to_broker,
};
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;

use crate::support::{put, until};

/// A first process that repeats what it is told.
fn echo(cwd: &Path) -> SidecarBroker {
    let options = BrokerOptions {
        cwd: cwd.to_owned(),
        on_attach: Box::new(|client| client.send(&json!({ "type": "welcome", "id": client.id() }))),
        on_line: Box::new(|line, client| {
            let said: Value = serde_json::from_str(&line).unwrap();
            if said["type"] == "leave" {
                return client.close();
            }
            if said["type"] != "silent" {
                let id = &said["requestId"];
                client.send(&json!({ "type": "response", "requestId": id, "said": said["say"] }));
            }
        }),
    };
    SidecarBroker::start(options).unwrap()
}

fn holder(broker: &SidecarBroker) -> LockHolder {
    let endpoint = broker.endpoint();
    LockHolder {
        pid: std::process::id(),
        token: "t".into(),
        started_at: "2026-11-14T01:40:00.000Z".into(),
        start_time: None,
        socket: Some(endpoint.socket.clone()),
        secret: Some(endpoint.secret.clone()),
        protocol_version: Some(endpoint.protocol_version),
    }
}

fn reader(text: &[u8], limit: usize) -> LineReader {
    LineReader::with_limit(Box::new(std::io::Cursor::new(text.to_vec())), limit)
}

#[tokio::test]
async fn every_process_hears_its_own_answers_and_what_is_for_all() {
    let dir = temp_dir();
    let broker = echo(&dir);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&broker.endpoint().socket)
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    let mut both = Vec::new();
    for name in ["from-a", "from-b"] {
        let mut attached = connect_to_broker(&holder(&broker)).await.unwrap();
        assert!(attached.next_line().await.unwrap().contains("welcome"));
        attached.send_line(&json!({ "requestId": "r1", "say": name }).to_string());
        both.push((name, attached));
    }
    assert_eq!(broker.client_count(), 2);
    for (name, attached) in &mut both {
        let answer: Value = serde_json::from_str(&attached.next_line().await.unwrap()).unwrap();
        assert_eq!(
            answer,
            json!({ "type": "response", "requestId": "r1", "said": name })
        );
    }
    broker
        .broadcast(&json!({ "type": "error", "message": "bad key sk-abcdefghijklmnopqrstuvwxyz" }));
    broker.broadcast_line(r#"{"type":"event"}"#);
    for (_, attached) in &mut both {
        let error = attached.next_line().await.unwrap();
        assert!(
            error.contains("[redacted") && !error.contains("ijklmnop"),
            "{error}"
        );
        assert_eq!(attached.next_line().await.unwrap(), r#"{"type":"event"}"#);
    }
    let (_, left) = both.pop().unwrap();
    drop(left);
    until("one process left", || broker.client_count() == 1).await;
    broker.close().await;
    assert_eq!(both[0].1.next_line().await, None);
    until("the end is seen", || !both[0].1.send_line("{}")).await;
    assert!(!Path::new(&broker.endpoint().socket).exists());
}

#[tokio::test]
async fn a_process_without_the_secret_is_refused() {
    let dir = temp_dir();
    let broker = echo(&dir);
    let refused = [
        LockHolder {
            secret: Some("wrong".into()),
            ..holder(&broker)
        },
        LockHolder {
            secret: Some("0".repeat(64)),
            ..holder(&broker)
        },
        LockHolder {
            protocol_version: Some(2),
            ..holder(&broker)
        },
        LockHolder {
            socket: None,
            ..holder(&broker)
        },
        LockHolder {
            socket: Some(dir.join("gone.sock").display().to_string()),
            ..holder(&broker)
        },
    ];
    for holder in refused {
        assert!(connect_to_broker(&holder).await.is_none());
    }
    assert_eq!(broker.client_count(), 0);
    #[cfg(unix)]
    for (first, answer) in [
        ("{torn", "invalid auth JSON"),
        ("{}", "unauthorized"),
        ("", "auth timeout"),
    ] {
        let stream = tokio::net::UnixStream::connect(&broker.endpoint().socket)
            .await
            .unwrap();
        let (read, mut write) = stream.into_split();
        if !first.is_empty() {
            write
                .write_all(format!("{first}\n").as_bytes())
                .await
                .unwrap();
        }
        let mut lines = LineReader::new(Box::new(read));
        let Some(InputLine::Text(line)) = lines.next().await else {
            panic!("no answer")
        };
        let line: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(line, json!({ "type": "attach.error", "message": answer }));
        assert_eq!(lines.next().await, None);
    }
}

#[cfg(unix)]
#[tokio::test]
async fn a_workspace_is_taken_or_shared_and_never_shared_with_a_silent_holder() {
    let dir = temp_dir();
    let short = Duration::from_millis(200);
    let Acquired::Primary(lock) = acquire_or_attach(&dir, short).await.unwrap() else {
        panic!("nobody is there")
    };
    lock.release();

    let path = project_paths(&dir).lock;
    let other = std::os::unix::process::parent_id();
    let mut held = json!({ "pid": other, "token": "foreign", "startedAt": "2026-11-14T01:40:00Z" });
    put(&path, held.to_string());
    let locked = acquire_or_attach(&dir, short).await.err().unwrap();
    assert_eq!(locked.code, PROJECT_LOCKED);

    let broker = echo(&dir);
    held["socket"] = broker.endpoint().socket.clone().into();
    held["secret"] = broker.endpoint().secret.clone().into();
    held["protocolVersion"] = broker.endpoint().protocol_version.into();
    put(&path, held.to_string());
    let Acquired::Attached {
        mut broker,
        holder_pid,
    } = acquire_or_attach(&dir, short).await.unwrap()
    else {
        panic!("the holder offers its socket")
    };
    assert_eq!(holder_pid, other);
    assert!(broker.next_line().await.unwrap().contains("welcome"));
}

type Failures = Arc<Mutex<Vec<(Option<String>, String)>>>;

#[tokio::test]
async fn every_request_gets_an_answer_also_when_the_first_process_ends() {
    let dir = temp_dir();
    let broker = echo(&dir);
    let attached = connect_to_broker(&holder(&broker)).await.unwrap();
    let (written, failed) = (Arc::<Mutex<Vec<String>>>::default(), Failures::default());
    let (lines, failures) = (Arc::clone(&written), Arc::clone(&failed));
    let forwarder = AttachedForwarder::start(
        attached,
        ForwarderOptions {
            write_line: Box::new(move |line| lines.lock().unwrap().push(line.into())),
            on_request_error: Box::new(move |id, message| {
                failures
                    .lock()
                    .unwrap()
                    .push((id.map(str::to_owned), message.into()));
            }),
        },
    );
    forwarder.send(r#"{"requestId":"done","say":"hi"}"#);
    forwarder.send(r#"{"requestId":"open","type":"silent"}"#);
    until("the first answer", || written.lock().unwrap().len() == 2).await;
    assert_eq!(forwarder.pending_count(), 1);
    let long = json!({ "requestId": "long", "say": "x".repeat(MAX_IPC_LINE_BYTES) });
    forwarder.send(&long.to_string());
    forwarder.send(r#"{"type":"leave"}"#);
    forwarder.closed().await;
    forwarder.send(r#"{"requestId":"late"}"#);
    forwarder.send("not JSON");
    let gone = "Primary sidecar disconnected before receiving the request";
    let expected = [
        (Some("long"), "command exceeds 4 MiB"),
        (
            Some("open"),
            "Primary sidecar disconnected before completing the request",
        ),
        (Some("late"), gone),
        (None, gone),
    ];
    let failed = failed.lock().unwrap();
    let failed: Vec<_> = failed
        .iter()
        .map(|(id, message)| (id.as_deref(), message.as_str()))
        .collect();
    assert_eq!(failed, expected);
    assert_eq!(forwarder.pending_count(), 0);
}

#[cfg(unix)]
#[tokio::test]
async fn a_line_over_the_limit_ends_the_connection_with_a_reason() {
    let dir = temp_dir();
    let broker = echo(&dir);
    let stream = tokio::net::UnixStream::connect(&broker.endpoint().socket)
        .await
        .unwrap();
    let (read, mut write) = stream.into_split();
    let endpoint = broker.endpoint();
    let auth = json!({
        "type": "attach.auth", "secret": endpoint.secret,
        "protocolVersion": endpoint.protocol_version,
    });
    write
        .write_all(format!("{auth}\n").as_bytes())
        .await
        .unwrap();
    let mut lines = LineReader::new(Box::new(read));
    for expected in ["attach.ok", "welcome"] {
        let Some(InputLine::Text(line)) = lines.next().await else {
            panic!("no {expected}")
        };
        assert!(line.contains(expected), "{line}");
    }
    let _ = write.write_all(&vec![b'x'; MAX_IPC_LINE_BYTES + 1]).await;
    let Some(InputLine::Text(line)) = lines.next().await else {
        panic!("no reason")
    };
    let line: Value = serde_json::from_str(&line).unwrap();
    let message = "command exceeds 4 MiB";
    assert_eq!(
        line,
        json!({ "type": "error", "code": "invalid_input", "message": message })
    );
    until("it is out", || broker.client_count() == 0).await;
}

#[tokio::test]
async fn lines_are_whole_and_never_longer_than_allowed() {
    let input = format!("{}more\n{{\"a\":1}}\r\n\nя\nrest", "x".repeat(40));
    let mut lines = reader(input.as_bytes(), 32);
    let mut read = Vec::new();
    while let Some(line) = lines.next().await {
        read.push(line);
    }
    let text = |text: &str| InputLine::Text(text.into());
    let rest = InputLine::Tail("rest".into());
    assert_eq!(
        read,
        [
            InputLine::Oversize,
            text("{\"a\":1}"),
            text(""),
            text("я"),
            rest
        ]
    );

    let (mut near, far) = tokio::io::duplex(8);
    let mut lines = LineReader::with_limit(Box::new(far), 6);
    for part in ["ab", "\u{434}"] {
        near.write_all(part.as_bytes()).await.unwrap();
        let waiting = tokio::time::timeout(Duration::from_millis(5), lines.next()).await;
        assert!(waiting.is_err(), "a dropped call loses nothing");
    }
    near.write_all(b"\n1234567").await.unwrap();
    assert_eq!(lines.next().await, Some(text("ab\u{434}")));
    assert_eq!(lines.next().await, Some(InputLine::Oversize));
    near.write_all(b"8\nok\n").await.unwrap();
    assert_eq!(lines.next().await, Some(text("ok")));
}
