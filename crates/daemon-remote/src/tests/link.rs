//! A computer linked to a server: pairing, calls, forwards and the refusals between them.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::json::JsonObject;
use fl_base::testing::temp_dir;
use fl_proto_services::server::LinkStatus;
use serde_json::{Value, json};

use super::support::{registry, remote, until};
use crate::server::link_client::{LinkClient, LinkClientOptions, server_origin};

fn object(value: Value) -> JsonObject {
    value.as_object().unwrap().clone()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn calls_reach_shared_folders_only_and_forwards_reach_the_server() {
    let server_profile = temp_dir();
    let profile = temp_dir();
    let project = temp_dir();
    let path = fl_base::paths::add_project(&profile, &project)
        .unwrap()
        .path
        .to_string_lossy()
        .into_owned();
    let server = remote(&server_profile, true).await;
    let commands: Arc<Mutex<Vec<Value>>> = Arc::default();
    let client = LinkClient::new(LinkClientOptions {
        profile: profile.to_owned(),
        version: "0.2.11".into(),
        registry: registry(&commands),
        command_timeout: Duration::from_secs(5),
        changed: Arc::new(|_| {}),
        online: Arc::new(|| {}),
    });
    for (address, reason) in [
        (server.url.as_str(), "bad_code"),
        ("http://127.0.0.1:1", "unreachable"),
        ("http://example.invalid", "bad_address"),
    ] {
        let refused = client
            .connect(address.into(), "000000".into())
            .await
            .unwrap_err();
        let told =
            fl_daemon_core::refused(&refused).unwrap_or_else(|| panic!("{reason}: {refused}"));
        let told = serde_json::to_value(told.reason).unwrap();
        assert_eq!(told, reason);
    }
    let code = server.code().await;
    // The server answers its `server.state` and `projects.list` itself here, both unknown to the
    // scripted Lines home, so the link is up with an error.
    client.connect(server.url.clone(), code).await.unwrap();
    assert_eq!(client.state().status, LinkStatus::Online);
    client.share(vec![path.clone()]).await.unwrap();
    assert!(client.share(vec!["/nowhere".into()]).await.is_err());

    let hub = server.control.hub().unwrap();
    until("the folder is shared", || hub.computer_for(&path).is_some()).await;
    let status = object(json!({ "type": "status", "sessionId": "s" }));
    let reply = hub.call(path.clone(), status).await.unwrap();
    assert_eq!(reply["echo"], "status");
    let write = object(json!({ "type": "files.write", "path": "x", "content": "x" }));
    let refused = hub.call(path.clone(), write).await.unwrap_err();
    assert_eq!(refused.message, "Not allowed");

    let answered = client.forward(object(json!({ "type": "server.state" })), None);
    assert_eq!(answered.await.unwrap(), "server.state");

    client.disconnect().await.unwrap();
    assert!(!profile.join("link").exists());
    until("the server dropped the device", || {
        hub.computers().is_empty()
    })
    .await;
    let gone = hub.call(path, object(json!({ "type": "status" }))).await;
    assert!(gone.unwrap_err().message.starts_with("Waiting for"));
    server.control.stop().await;
}

#[test]
fn a_server_is_reached_over_https_or_on_this_computer() {
    assert_eq!(
        server_origin("https://box.example/pair#x").unwrap(),
        "https://box.example"
    );
    assert_eq!(
        server_origin("http://127.0.0.1:4318/").unwrap(),
        "http://127.0.0.1:4318"
    );
    assert!(server_origin("http://box.example").is_err());
    assert!(server_origin("box.example").is_err());
}
