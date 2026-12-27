//! Requests at the edge of what the listener takes: what is refused stays refused in every spelling.

use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::extract::Request;
use fl_base::BoxFuture;
use fl_base::testing::temp_dir;
use fl_daemon_core::refused;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use super::support::{Remote, registry, remote};
use crate::devices::Devices;
use crate::github::{GitHubHook, receive_webhook};
use crate::media::{MediaRequest, workspace_media};
use crate::server::host::{ServerHost, ServerHostOptions};
use crate::storage::Storage;

/// The whole answer to a request that is written as it is.
async fn raw(remote: &Remote, line: &str, headers: &str, body: &str) -> String {
    let host = remote.url.trim_start_matches("http://");
    let length = body.len();
    let text = format!(
        "{line} HTTP/1.1\r\nhost: {host}\r\norigin: {}\r\nconnection: close\r\ncontent-type: application/json\r\ncontent-length: {length}\r\n{headers}\r\n{body}",
        remote.url
    );
    send(host, &text).await
}

async fn send(host: &str, text: &str) -> String {
    let mut stream = TcpStream::connect(host).await.unwrap();
    stream.write_all(text.as_bytes()).await.unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.unwrap();
    answer
}

fn status(answer: &str) -> &str {
    answer.split(' ').nth(1).unwrap()
}

#[tokio::test]
async fn a_path_with_dots_is_the_path_it_leads_to() {
    let profile = temp_dir();
    let remote = remote(&profile, false).await;
    for path in [
        "/x/../api/session",
        "/api/./session",
        "/x/%2e%2e/api/session",
    ] {
        let answer = raw(&remote, &format!("GET {path}"), "", "").await;
        assert_eq!(status(&answer), "401", "{path}");
    }

    let code = remote.code().await;
    let pair = json!({ "code": code, "label": "\u{1f600}".repeat(41) }).to_string();
    let paired = raw(&remote, "POST /api/pair", "", &pair).await;
    assert_eq!(status(&paired), "200");
    let cookie = paired
        .split("set-cookie: ")
        .nth(1)
        .unwrap()
        .split(';')
        .next()
        .unwrap();
    // A proxy may split the cookies of a browser into two headers.
    let split = format!("cookie: other=1\r\ncookie: {cookie}\r\n");
    assert_eq!(
        status(&raw(&remote, "GET /api/session", &split, "").await),
        "200"
    );
    let nameless = format!("GET /api/session HTTP/1.1\r\nconnection: close\r\n{split}\r\n");
    let host = remote.url.trim_start_matches("http://");
    assert_eq!(status(&send(host, &nameless).await), "403");

    for field in ["label", "layout", "kind"] {
        let mut body = json!({ "code": remote.code().await });
        body[field] = Value::Null;
        let answer = raw(&remote, "POST /api/pair", "", &body.to_string()).await;
        assert_eq!(status(&answer), "422", "{field}");
    }
    remote.control.stop().await;
}

#[tokio::test]
async fn a_device_removed_while_it_connects_keeps_no_stream() {
    let storage = Arc::new(Storage::open(&temp_dir()).unwrap());
    let devices = Devices::new(storage, Arc::new(|| {}));
    let closed = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&closed);
    let close = Box::new(move || {
        seen.fetch_add(1, SeqCst);
    });
    let _stream = devices.connect("dev_gone", close, Arc::new(|| {}));
    assert_eq!(closed.load(SeqCst), 1);
}

#[tokio::test]
async fn a_delivery_without_names_is_refused() {
    struct Hook(AtomicUsize);
    impl GitHubHook for Hook {
        fn verify(&self, _: Vec<u8>, _: Option<String>) -> BoxFuture<'static, bool> {
            Box::pin(async { true })
        }
        fn deliver(&self, _: String, _: String, _: String) {
            self.0.fetch_add(1, SeqCst);
        }
    }
    let hook = Hook(AtomicUsize::new(0));
    for (id, event) in [("", "push"), ("1", "")] {
        let request = Request::post("/api/github/webhook")
            .header("x-github-delivery", id)
            .header("x-github-event", event)
            .body(Body::from("{}"))
            .unwrap();
        let error = receive_webhook(request, &hook).await.unwrap_err();
        assert_eq!(refused(&error).unwrap().status, 400);
    }
    assert_eq!(hook.0.load(SeqCst), 0);
}

#[tokio::test]
async fn a_media_path_is_read_as_text_first() {
    let folder = temp_dir();
    std::fs::write(folder.join("a.png"), "png").unwrap();
    let get = async |query: &str| {
        let request = MediaRequest {
            host: "workspace",
            query,
            range: None,
            head: false,
        };
        workspace_media(folder.to_str().unwrap(), &folder.join("atlas"), request).await
    };
    assert_eq!(get("path=a.png/").await.status(), 200);
    assert_eq!(get("path=gone/../a.png").await.status(), 200);
    let gone = get("path=b.png").await;
    assert_eq!(gone.status(), 404);
    assert_eq!(gone.headers()["content-type"], "text/plain;charset=utf-8");
}

#[tokio::test]
async fn only_pictures_of_the_personal_atlas_go_out_from_beyond_the_workspace() {
    let (workspace, atlas) = (temp_dir(), temp_dir());
    std::fs::write(atlas.join("a.png"), "png").unwrap();
    std::fs::write(atlas.join("a.pdf"), "%PDF-1.4").unwrap();
    for (name, status) in [("a.png", 200), ("a.pdf", 415)] {
        let query = format!("path={}", atlas.join(name).display());
        let request = MediaRequest {
            host: "workspace",
            query: &query,
            range: None,
            head: false,
        };
        let got = workspace_media(workspace.to_str().unwrap(), &atlas, request).await;
        assert_eq!(got.status(), status, "{name}");
    }
}

#[tokio::test]
async fn a_server_takes_only_whole_providers_and_real_names() {
    let commands: Arc<Mutex<Vec<Value>>> = Arc::default();
    let host = ServerHost::new(ServerHostOptions {
        profile: temp_dir().to_owned(),
        version: "0.2.11".into(),
        url: "https://box.example".into(),
        name: "box".into(),
        registry: registry(&commands),
        hub: Arc::new(|| None),
        home: Arc::new(|| None),
        stop_lines: Arc::new(|| Box::pin(async { Ok(()) })),
        start_lines: Arc::new(|| Box::pin(async { Ok(()) })),
        command_timeout: Duration::from_secs(5),
    });
    for command in [
        json!({ "type": "server.providers.copy", "providers": { "a": { "apiKey": "k" } } }),
        json!({ "type": "server.clone", "url": "nowhere", "name": null }),
    ] {
        let error = host.run(command).await.unwrap_err();
        assert_eq!(refused(&error).unwrap().status, 422, "{}", error.message);
    }
}
