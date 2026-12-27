//! The listener, pairing and the cookie of a phone, over real sockets.

use fl_base::testing::temp_dir;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

use super::support::remote;
use crate::http::client;

type Ws =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_phone_pairs_opens_a_saved_folder_and_runs_a_command() {
    let profile = temp_dir();
    let project = temp_dir();
    std::fs::create_dir_all(profile.join("ui/assets")).unwrap();
    std::fs::write(profile.join("ui/index.html"), "<page>").unwrap();
    std::fs::write(profile.join("ui/assets/a.js"), "js").unwrap();
    let path = fl_base::paths::add_project(&profile, &project)
        .unwrap()
        .path
        .to_string_lossy()
        .into_owned();
    let remote = remote(&profile, false).await;
    let http = client().unwrap();
    let url = |path: &str| format!("{}{path}", remote.url);

    let page = http.get(url("/pair")).send().await.unwrap();
    assert_eq!(page.headers()["cache-control"], "no-cache");
    assert_eq!(page.text().await.unwrap(), "<page>");
    let asset = http.get(url("/assets/a.js")).send().await.unwrap();
    assert!(
        asset.headers()["cache-control"]
            .to_str()
            .unwrap()
            .contains("immutable")
    );
    let escaped = http
        .get(url("/%2e%2e/remote/secrets.json"))
        .send()
        .await
        .unwrap();
    assert_eq!(escaped.text().await.unwrap(), "<page>");

    let without = http.get(url("/api/session")).send().await.unwrap();
    assert_eq!(without.status(), 401);
    let code = remote.code().await;
    let body = json!({ "code": code, "label": "My phone" }).to_string();
    let pair = |origin: &str| {
        http.post(url("/api/pair"))
            .header("content-type", "application/json")
            .header("origin", origin)
            .body(body.clone())
            .send()
    };
    assert_eq!(pair("http://elsewhere").await.unwrap().status(), 403);
    let paired = pair(&remote.url).await.unwrap();
    assert_eq!(paired.status(), 200);
    let cookie = paired.headers()["set-cookie"].to_str().unwrap().to_owned();
    assert!(cookie.contains("HttpOnly; SameSite=Strict; Path=/; Max-Age=2592000"));
    assert_eq!(pair(&remote.url).await.unwrap().status(), 401);
    let cookie = cookie.split(';').next().unwrap().to_owned();

    let send = |method: reqwest::Method, path: &str, body: Option<Value>| {
        let mut request = http
            .request(method, url(path))
            .header("cookie", &cookie)
            .header("origin", &remote.url);
        if let Some(body) = body {
            request = request
                .header("content-type", "application/json")
                .body(body.to_string());
        }
        async move {
            let response = request.send().await.unwrap();
            let status = response.status().as_u16();
            let value: Value = serde_json::from_str(&response.text().await.unwrap()).unwrap();
            (status, value)
        }
    };
    use reqwest::Method as M;
    let (status, session) = send(M::GET, "/api/session", None).await;
    assert_eq!(
        (status, &session["device"]["label"]),
        (200, &json!("My phone"))
    );
    assert_eq!(session["device"]["current"], true);
    assert!(session["vapidPublicKey"].is_string());

    let (_, projects) = send(M::GET, "/api/projects", None).await;
    assert_eq!(projects["projects"][0]["path"], json!(path));
    assert_eq!(projects["projects"][1]["projectless"], true);
    let other = Some(json!({ "cwd": "/etc" }));
    assert_eq!(send(M::POST, "/api/workspaces", other).await.0, 403);
    let (status, opened) = send(M::POST, "/api/workspaces", Some(json!({ "cwd": path }))).await;
    assert_eq!(status, 200);
    let id = opened["workspace"]["id"].as_str().unwrap();
    let command = json!({ "type": "status", "requestId": "r1", "sessionId": "s" });
    let (status, reply) = send(
        M::POST,
        &format!("/api/workspaces/{id}/commands"),
        Some(command),
    )
    .await;
    assert_eq!((status, &reply["echo"]), (200, &json!("status")));

    let upload = http
        .post(url(&format!("/api/workspaces/{id}/uploads")))
        .header("cookie", &cookie)
        .header("origin", &remote.url)
        .header("content-type", "text/plain")
        .header("x-file-name", "a%20b.txt")
        .body("data")
        .send()
        .await
        .unwrap();
    let saved: Value = serde_json::from_str(&upload.text().await.unwrap()).unwrap();
    assert!(saved["path"].as_str().unwrap().ends_with("-a b.txt"));
    // 120 Cyrillic letters pass the name check and are more bytes than a file system takes.
    let long = http
        .post(url(&format!("/api/workspaces/{id}/uploads")))
        .header("cookie", &cookie)
        .header("origin", &remote.url)
        .header("content-type", "text/plain")
        .header("x-file-name", format!("{}.txt", "%D1%84".repeat(116)))
        .body("data")
        .send()
        .await
        .unwrap();
    assert_eq!(long.status(), 200);
    let media = format!("/api/workspaces/{id}/protocol/flecten-media/workspace/?path=.flecten");
    let refused = http
        .get(url(&media))
        .header("cookie", &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(refused.status(), 403);

    let (_, devices) = send(M::GET, "/api/devices", None).await;
    let device = devices["devices"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(
        send(M::DELETE, &format!("/api/devices/{device}"), None)
            .await
            .0,
        200
    );
    assert_eq!(send(M::GET, "/api/session", None).await.0, 401);
    remote.control.stop().await;
}

#[tokio::test]
async fn a_device_that_may_no_longer_sign_in_hears_nothing_and_goes() {
    let profile = temp_dir();
    std::fs::create_dir_all(profile.join("remote")).unwrap();
    let devices = json!([{
        "id": "old", "label": "Lost phone", "createdAt": "2020-01-01T00:00:00.000Z",
        "lastSeenAt": "2020-01-01T00:00:00.000Z", "secretHash": "0".repeat(64),
        // Nothing listens there: a send would fail, not count.
        "push": { "endpoint": "http://127.0.0.1:1/push", "keys": { "p256dh": "", "auth": "" } },
    }]);
    std::fs::write(profile.join("remote/devices.json"), devices.to_string()).unwrap();
    let remote = remote(&profile, false).await;
    let parts = ["v1", "remote", "test-push"].map(str::to_owned);
    let request = axum::extract::Request::builder()
        .method("POST")
        .body(axum::body::Body::empty())
        .unwrap();
    remote.control.handle(request, &parts).await.unwrap();
    let kept = std::fs::read_to_string(profile.join("remote/devices.json")).unwrap();
    assert_eq!(serde_json::from_str::<Value>(&kept).unwrap(), json!([]));
    remote.control.stop().await;
}

#[tokio::test]
async fn a_setting_that_does_not_move_the_listener_keeps_it_and_its_codes() {
    let profile = temp_dir();
    let remote = remote(&profile, false).await;
    let code = remote.code().await;
    let parts = ["v1", "remote"].map(str::to_owned);
    let request = axum::extract::Request::builder()
        .method("PATCH")
        .header("content-type", "application/json")
        .body(axum::body::Body::from(r#"{"keepAwake":false}"#))
        .unwrap();
    remote.control.handle(request, &parts).await.unwrap();
    let paired = client()
        .unwrap()
        .post(format!("{}/api/pair", remote.url))
        .header("content-type", "application/json")
        .header("origin", &remote.url)
        .body(json!({ "code": code, "label": "My phone" }).to_string())
        .send()
        .await
        .unwrap();
    assert!(paired.status().is_success(), "{}", paired.status());
    remote.control.stop().await;
}

#[tokio::test]
async fn guessing_codes_blocks_the_address() {
    let profile = temp_dir();
    let remote = remote(&profile, false).await;
    let http = client().unwrap();
    let mut statuses = Vec::new();
    for _ in 0..12 {
        let response = http
            .post(format!("{}/api/pair", remote.url))
            .header("content-type", "application/json")
            .header("origin", &remote.url)
            .body(r#"{"code":"AAAA-AAAA AAAA"}"#)
            .send()
            .await
            .unwrap();
        statuses.push(response.status().as_u16());
    }
    assert_eq!(statuses[..10], [401; 10]);
    assert_eq!(statuses[10..], [429, 429]);
    // A right code does not get through while the address is blocked.
    let code = remote.code().await;
    let response = http
        .post(format!("{}/api/pair", remote.url))
        .header("content-type", "application/json")
        .header("origin", &remote.url)
        .body(format!(r#"{{"code":"{code}"}}"#))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 429);
    remote.control.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn paired_devices_relay_share_frames_until_one_is_removed() {
    let profile = temp_dir();
    std::fs::create_dir_all(profile.join("ui/vr")).unwrap();
    std::fs::write(profile.join("ui/index.html"), "Home").unwrap();
    std::fs::write(profile.join("ui/vr/index.html"), "VR").unwrap();
    let remote = remote(&profile, false).await;
    let http = client().unwrap();
    let url = |path: &str| format!("{}{path}", remote.url);
    let redirect = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    let moved = redirect.get(url("/vr")).send().await.unwrap();
    assert_eq!(
        (moved.status().as_u16(), &moved.headers()["location"]),
        (308, &"/vr/".parse().unwrap())
    );
    assert_eq!(
        http.get(url("/vr/"))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap(),
        "VR"
    );
    #[cfg(unix)]
    {
        let link = std::os::unix::fs::symlink::<std::path::PathBuf, std::path::PathBuf>;
        std::fs::write(profile.join("index.html"), "outside").unwrap();
        std::fs::create_dir(profile.join("ui/linked")).unwrap();
        link(
            profile.join("index.html"),
            profile.join("ui/linked/index.html"),
        )
        .unwrap();
        let page = http.get(url("/linked/")).send().await.unwrap();
        assert_eq!(page.text().await.unwrap(), "Home");
    }
    assert_eq!(
        http.get(url("/api/share")).send().await.unwrap().status(),
        401
    );

    let pair = async || {
        let body = json!({ "code": remote.code().await }).to_string();
        let paired = http
            .post(url("/api/pair"))
            .header("content-type", "application/json")
            .header("origin", &remote.url)
            .body(body)
            .send()
            .await
            .unwrap();
        let cookie = paired.headers()["set-cookie"].to_str().unwrap();
        let cookie = cookie.split(';').next().unwrap().to_owned();
        let paired: Value = serde_json::from_str(&paired.text().await.unwrap()).unwrap();
        let address = url("/api/share").replace("http:", "ws:");
        let mut request = address.into_client_request().unwrap();
        let headers = request.headers_mut();
        headers.insert("cookie", cookie.parse().unwrap());
        headers.insert("origin", remote.url.parse().unwrap());
        let (socket, _) = tokio_tungstenite::connect_async(request).await.unwrap();
        (
            socket,
            cookie,
            paired["device"]["id"].as_str().unwrap().to_owned(),
        )
    };
    let (mut left, cookie, _) = pair().await;
    let (mut right, _, id) = pair().await;
    let peers = |count: u8| format!(r#"{{"type":"peers","count":{count}}}"#);
    let next = async |socket: &mut Ws| match socket.next().await {
        Some(Ok(Message::Text(text))) => Some(text.to_string()),
        _ => None,
    };
    assert_eq!(next(&mut left).await, Some(peers(1)));
    assert_eq!(next(&mut left).await, Some(peers(2)));
    assert_eq!(next(&mut right).await, Some(peers(2)));
    let offer = json!({ "type": "offer", "sdp": "test" }).to_string();
    left.send(Message::Text(offer.clone().into()))
        .await
        .unwrap();
    assert_eq!(next(&mut right).await, Some(offer));
    let removed = http
        .delete(url(&format!("/api/devices/{id}")))
        .header("cookie", &cookie)
        .header("origin", &remote.url)
        .send()
        .await
        .unwrap();
    assert_eq!(removed.status(), 200);
    assert_eq!(next(&mut left).await, Some(peers(1)));
    assert_eq!(next(&mut right).await, None);
    remote.control.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn folders_of_other_computers_and_answers_are_refused_to_the_wrong_caller() {
    let profile = temp_dir();
    let remote = remote(&profile, false).await;
    let http = client().unwrap();
    let post = async |path: &str, cookie: &str, body: Value| {
        http.post(format!("{}{path}", remote.url))
            .header("content-type", "application/json")
            .header("origin", &remote.url)
            .header("cookie", cookie)
            .body(body.to_string())
            .send()
            .await
            .unwrap()
    };
    let pair = async |kind: Option<&str>| {
        let mut body = json!({ "code": remote.code().await });
        if let Some(kind) = kind {
            body["kind"] = json!(kind);
        }
        let paired = post("/api/pair", "", body).await;
        let cookie = paired.headers()["set-cookie"].to_str().unwrap();
        cookie.split(';').next().unwrap().to_owned()
    };
    let (browser, computer) = (pair(None).await, pair(Some("computer")).await);
    let away = json!({ "cwd": "/anywhere", "location": "pc_0123456789abcdef" });
    let answer = json!({ "project": "/p", "sessionId": "s", "approvalId": "a", "allow": true });
    for (path, cookie, body, status) in [
        ("/api/workspaces", &browser, &away, 403),
        ("/api/workspaces", &computer, &away, 403),
        ("/api/answer", &computer, &answer, 403),
        // Never offered, so nothing is open to answer.
        ("/api/answer", &browser, &answer, 409),
    ] {
        let response = post(path, cookie, body.clone()).await;
        assert_eq!(response.status().as_u16(), status, "{path} {cookie}");
    }
    remote.control.stop().await;
}
