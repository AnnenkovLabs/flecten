//! Wire formats, rules and limits: push encryption, notifications, media, clone and download.

use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use fl_base::testing::temp_dir;
use fl_base::{Abort, hash};
use fl_proto_services::computers::{ComputerActivity, ComputerProject};
use fl_proto_services::remote::RemotePushKind;
use serde_json::json;

use crate::away::{AwayChats, Watched};
use crate::cloudflared::{Pin, Source, platform, resolve_cloudflared};
use crate::media::byte_range;
use crate::protocols::{MCP_APP_FRAME, MODULE_FRAME, mcp_app_csp};
use crate::server::host_projects::clone_folder;
use crate::turn::{ChatEvent, Turn};
use crate::web_push::{generate_vapid, seal};

fn bytes(text: &str) -> Vec<u8> {
    URL_SAFE_NO_PAD.decode(text).unwrap()
}

/// RFC 8291, appendix A.
#[test]
fn a_push_record_is_encrypted_as_the_standard_says() {
    let client = bytes(
        "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4",
    );
    let sender = bytes(
        "BP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A8",
    );
    let salt: [u8; 16] = bytes("DGv6ra1nlYgDCS1FRnbzlw").try_into().unwrap();
    let body = seal(
        b"When I grow up, I want to be a watermelon",
        &bytes("kyrL1jIIOHEzg3sM2ZWRHDRB62YACZhhSlknJ672kSs"),
        &client,
        &sender,
        &bytes("BTBZMqHH6r4Tts7J_aSIgg"),
        &salt,
    )
    .unwrap();
    assert_eq!(
        URL_SAFE_NO_PAD.encode(&body[86..]),
        "8pfeW0KbunFT06SuDKoJH9Ql87S1QUrdirN6GcG7sFz1y1sqLgVi1VhjVkHsUoEsbI_0LpXMuGvnzQ"
    );
    let vapid = generate_vapid().unwrap();
    assert_eq!(bytes(&vapid.public_key).len(), 65);
    assert!(
        vapid
            .private_key
            .starts_with("-----BEGIN PRIVATE KEY-----\n")
    );
}

#[test]
fn a_turn_tells_of_waits_and_one_end() {
    let mut turn = Turn::default();
    let mut tell =
        |event: serde_json::Value| turn.update(serde_json::from_value::<ChatEvent>(event).unwrap());
    tell(json!({ "type": "session.started", "prompt": "go", "sessionId": "s" }));
    let ask = json!({ "type": "approval.requested", "approval": { "id": "a" } });
    assert_eq!(tell(ask.clone()), Some(RemotePushKind::Approval));
    assert_eq!(tell(ask), None);
    let nested = json!({ "type": "worker.event", "event": {
        "type": "subagent.event", "event": { "type": "question.requested", "question": { "id": "q" } },
    } });
    assert_eq!(tell(nested), Some(RemotePushKind::Question));
    let end =
        |reason: &str| json!({ "type": "session.finished", "result": { "stopReason": reason } });
    assert_eq!(tell(end("budget")), Some(RemotePushKind::Failed));
    assert_eq!(tell(end("done")), None);
    tell(json!({ "type": "session.started", "prompt": "x", "actor": "agent" }));
    assert_eq!(tell(end("done")), None);
    tell(json!({ "type": "session.started", "prompt": "x" }));
    assert_eq!(tell(end("stopped")), None);
    assert!(
        serde_json::from_value::<ChatEvent>(json!({ "type": "error", "code": "other" })).is_err()
    );
}

fn watched(online: bool, revision: u64, running: bool, approvals: u64) -> Watched {
    let projects: Vec<ComputerProject> = serde_json::from_value(json!([{
        "path": "/p", "projectRoot": "/p", "name": "P", "trust": "trusted",
        "sessions": [{ "id": "s", "title": "T" }],
    }]))
    .unwrap();
    Watched {
        id: "pc".into(),
        name: "Desk".into(),
        online,
        epoch: "e".into(),
        revision,
        activity: vec![ComputerActivity {
            cwd: "/p".into(),
            session_id: "s".into(),
            running,
            approvals,
            questions: 0,
        }],
        projects,
    }
}

#[test]
fn after_a_long_outage_only_what_still_waits_is_told() {
    let mut away = AwayChats::default();
    assert!(away.check(&[watched(true, 1, true, 0)], 0).is_empty());
    let told = away.check(&[watched(true, 2, false, 0)], 10);
    assert_eq!((told.len(), told[0].kind), (1, RemotePushKind::Done));

    away.check(&[watched(true, 3, true, 0)], 20);
    away.check(&[watched(false, 3, true, 0)], 30);
    let told = away.check(&[watched(true, 4, false, 1)], 200_000);
    assert_eq!((told.len(), told[0].kind), (1, RemotePushKind::Approval));
}

#[test]
fn ranges_frames_policies_and_clone_names() {
    assert_eq!(byte_range("bytes=2-", 10), Some(Ok((2, 9))));
    assert_eq!(byte_range("bytes=-3", 10), Some(Ok((7, 9))));
    assert_eq!(byte_range("bytes=0-99, 3-4", 10), Some(Ok((0, 9))));
    assert_eq!(byte_range("bytes=10-", 10), Some(Err(())));
    assert_eq!(byte_range("items=1", 10), None);

    // The same documents the desktop window serves.
    let module = include_str!("../../../../shell/module-frame.mjs");
    let widget = include_str!("../../../../shell/mcp-app-protocol.mjs");
    assert!(module.contains(&format!("`{MODULE_FRAME}`")));
    assert!(widget.contains(&format!("`{MCP_APP_FRAME}`")));

    let csp = mcp_app_csp(&json!({
        "connectDomains": ["https://*.ok.dev:443/x", "http://evil.dev", "ws://localhost:*", "https://a.dev; script-src *"],
    }));
    assert!(
        csp.contains("connect-src https://*.ok.dev:443/x ws://localhost:*;"),
        "{csp}"
    );
    assert!(csp.contains("form-action 'none'"));
    assert!(!csp.contains("'self'"));

    assert_eq!(clone_folder("https://h/o/repo.git", None).unwrap(), "repo");
    assert_eq!(clone_folder("git@h:o/repo.git", None).unwrap(), "repo");
    assert!(clone_folder("file:///etc", None).is_err());
    assert!(clone_folder("-oProxy=x@h:y", None).is_err());
    assert!(clone_folder("https://h/o/repo", Some("../x")).is_err());
}

#[tokio::test]
async fn a_download_is_installed_only_when_its_hash_matches() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let server = fl_daemon_core::serve(
        listener,
        Arc::new(|_| Box::pin(async { axum::response::Response::new("binary".into()) })),
    )
    .unwrap();
    let profile = temp_dir();
    let folder = profile.join("remote/bin");
    let source = |sha256: String| {
        let pin = Pin {
            asset: "cloudflared-test".into(),
            sha256,
            archive: false,
        };
        let key: &'static str = Box::leak(platform().into_boxed_str());
        Source {
            base: format!("http://{}", server.address()),
            pins: [(key, pin)].into(),
        }
    };
    // Whatever is installed on this machine must not answer for the download.
    let resolve = async |sha256: String| {
        let source = source(sha256);
        if fl_base::env::which("cloudflared").is_some() {
            return None;
        }
        Some(resolve_cloudflared(&profile, &Abort::new(), &source, None).await)
    };
    let Some(wrong) = resolve("0".repeat(64)).await else {
        return;
    };
    assert!(wrong.is_err());
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
    let path = resolve(hash::sha256_hex(b"binary"))
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(std::fs::read(path).unwrap(), b"binary");
}
