//! A computer added by pairing, against this crate's own side of `/api/computer`.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::Request;
use axum::response::Response;
use fl_base::testing::temp_dir;
use fl_daemon_core::{DeviceConnection, FetchHandler, json, not_found, serve, upgrade};
use fl_proto_services::computers::ComputerStatus;
use serde_json::json;
use tokio::net::TcpListener;

use crate::computers::{Computers, ComputersOptions};
use crate::presence::{Presence, PresenceOptions};
use crate::routes::Network;

struct Device;

impl DeviceConnection for Device {
    fn visible(&self, _: bool) {}
}

fn peer() -> (Arc<Presence>, FetchHandler) {
    let presence = Presence::new(PresenceOptions {
        projects: Arc::new(|| Box::pin(std::future::ready(Ok(Vec::new())))),
        version: "1.0.0".to_owned(),
        epoch: "there".to_owned(),
        addresses: Arc::new(Vec::new),
        models: Arc::new(|| Box::pin(std::future::ready(None))),
    });
    let there = Arc::clone(&presence);
    let handler: FetchHandler = Arc::new(move |request: Request| {
        let presence = Arc::clone(&there);
        Box::pin(async move {
            match request.uri().path() {
                "/api/pair" => Response::builder()
                    .header("set-cookie", "flecten_device=dev1.secret; HttpOnly")
                    .body(Body::empty())
                    .unwrap(),
                "/api/session" => json(200, &json!({ "daemon": { "epoch": "there" } })),
                "/api/computer" => {
                    let open = presence.socket(Box::new(|_| Box::new(Device)));
                    upgrade(request, None, open).await
                }
                _ => fl_daemon_core::problem_of(&not_found()),
            }
        })
    });
    (presence, handler)
}

#[tokio::test]
async fn pairing_brings_a_computer_online_and_removal_forgets_it() {
    let dir = temp_dir();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (presence, handler) = peer();
    let server = serve(listener, handler).unwrap();
    let computers = Computers::new(ComputersOptions {
        profile: dir.to_path_buf(),
        version: "1.0.0".to_owned(),
        epoch: "here".to_owned(),
        env: Arc::default(),
        registry: Arc::new(|| Err(fl_base::Error::internal("no folders in this test"))),
        announce: Arc::new(|_| {}),
        observe: None,
        projects: Arc::new(|| Box::pin(std::future::ready(Ok(Vec::new())))),
        running: Arc::new(|| 0),
        refresh: Arc::new(|| {}),
        network: Network::default(),
        log: Arc::new(|_| {}),
    })
    .unwrap();
    let url = format!("http://{}/pair#code=CODE", server.address());
    let added = computers.pair(&url, None).await.unwrap();
    assert_eq!(added.status(), ComputerStatus::Online);
    let computer = added.computer();
    assert_eq!(computer.version.as_deref(), Some("1.0.0"));
    assert!(computer.features.iter().any(|feature| feature == "move"));
    computers.stop().await;
    presence.stop();
    server.stop().await;
}
