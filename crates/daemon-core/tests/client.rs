use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::Abort;
use fl_base::paths::{DaemonRecord, write_daemon_record};
use fl_base::testing::temp_dir;
use fl_daemon_core::{
    DaemonClient, ProblemCode, ProfileDaemon, Retention, Server, body, json as answer,
    locate_daemon, problem, refused, serve,
};
use fl_ports::DaemonLink;
use fl_proto_services::computers::ComputerErrorCode;
use serde_json::{Value, json};
use tokio::net::TcpListener;

use crate::support::{code, hello, object};

/// A server that notes every request and answers it with what the test wants.
async fn answering(
    reply: fn(&str) -> axum::response::Response,
) -> (Server, DaemonClient, Arc<Mutex<Vec<String>>>) {
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let notes = Arc::clone(&asked);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let server = serve(
        listener,
        Arc::new(move |request| {
            let notes = Arc::clone(&notes);
            Box::pin(async move {
                let line = format!("{} {}", request.method(), request.uri());
                let sent = body(request)
                    .await
                    .map(|body| body.to_string())
                    .unwrap_or_default();
                notes
                    .lock()
                    .unwrap()
                    .push(format!("{line} {sent}").trim().to_owned());
                reply(&line)
            })
        }),
    )
    .unwrap();
    let client = DaemonClient::new(&format!("http://{}", server.address()), "token");
    (server, client, asked)
}

#[tokio::test]
async fn a_failure_keeps_the_code_and_the_reason_of_the_daemon() {
    let (_server, client, _) = answering(|line| match line {
        "GET /v1/link" => {
            let reason = Some(ComputerErrorCode::ALL[0]);
            problem(502, ProblemCode::CommandRefused, "no way", &[], reason)
        }
        "POST /v1/workspaces/w/commands" => answer(200, &json!([])),
        _ => answer(500, &json!({ "error": "what" })),
    })
    .await;
    let error = client.call("GET", "/v1/link", None).await.unwrap_err();
    assert_eq!(
        (error.message.as_str(), error.code.as_str()),
        ("no way", "command_refused")
    );
    let refused = refused(&error).unwrap();
    assert_eq!(
        (refused.status, refused.reason),
        (502, Some(ComputerErrorCode::ALL[0]))
    );

    let error = client.hello().await.unwrap_err();
    assert_eq!(error.message, "HTTP 500");
    assert_eq!(code::<()>(Err(error)), (500, "http_error".into()));
    let command = object(json!({ "type": "status" }));
    assert_eq!(
        code(client.send("w", command).await),
        (502, "invalid_reply".into())
    );
}

fn state(enabled: bool) -> Value {
    json!({
        "enabled": enabled, "port": 4100, "lan": false, "keepAwake": false, "background": false,
        "routes": [], "devices": [],
    })
}

#[tokio::test]
async fn remote_control_is_switched_on_for_a_computer_without_opening_it_to_the_network() {
    let (_server, client, asked) = answering(|line| match line {
        "GET /v1/remote" | "DELETE /v1/remote/devices/a%20b%2Fc" => answer(200, &state(false)),
        "PATCH /v1/remote" => answer(200, &state(true)),
        _ => answer(
            200,
            &json!({ "code": "ABCD-EFGH", "expiresAt": "2026-12-25T10:00:00.000Z", "links": [] }),
        ),
    })
    .await;
    let computer = client.remote_computer(true).await.unwrap();
    assert_eq!((computer.port, computer.code), (4100, None));
    let private = r#"{"enabled":true,"lan":false,"tailscale":false,"cloudflare":{"mode":"off"}}"#;
    assert_eq!(
        *asked.lock().unwrap(),
        [
            "GET /v1/remote".to_owned(),
            format!("PATCH /v1/remote {private}")
        ]
    );
    assert!(!client.revoke("a b/c").await.unwrap().enabled);
}

#[tokio::test]
async fn a_daemon_of_another_protocol_is_an_error_and_a_dead_one_is_absent() {
    let (server, client, _) = answering(|_| {
        let mut other = hello(Retention::Always);
        other.protocol_version = 2;
        answer(200, &json!(other))
    })
    .await;
    assert_eq!(client.hello().await.unwrap().protocol_version, 2);
    let profile = temp_dir();
    let link = ProfileDaemon::new(profile.to_path_buf());
    assert!(!link.known());
    let missing = link
        .call("GET", "/v1/hello".into(), None, Abort::new())
        .await
        .unwrap_err();
    assert_eq!(missing.message, "The daemon is not running.");

    let record = DaemonRecord {
        name: "flectend".into(),
        pid: std::process::id(),
        url: format!("http://{}", server.address()),
        token: "a".repeat(64),
        protocol_version: 1,
        version: "0.2.11".into(),
        epoch: "0123456789abcdef".into(),
        started_at: "2026-12-25T10:00:00.000Z".into(),
        owned: true,
    };
    write_daemon_record(&profile, &record).unwrap();
    assert!(link.known());
    let answer = link
        .call("GET", "/v1/hello".into(), None, Abort::new())
        .await
        .unwrap();
    assert_eq!(answer["protocolVersion"], 2);
    assert_eq!(
        link.command_timeout("git.run", Duration::ZERO),
        Duration::from_secs(19 * 60)
    );

    let error = locate_daemon(&profile).await.err().unwrap();
    assert_eq!(
        error.message,
        "flectend 0.2.11 speaks protocol 2, this client speaks 1"
    );
    assert_eq!(code::<()>(Err(error)), (409, "protocol_mismatch".into()));
    server.stop().await;
    assert!(locate_daemon(&profile).await.unwrap().is_none());
}
