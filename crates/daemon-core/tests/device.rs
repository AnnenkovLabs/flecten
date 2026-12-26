use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::testing::temp_dir;
use fl_daemon_core::{
    DeviceConnection, RemoteStream, SSE_HEARTBEAT, WorkspaceContext, problem_of, serve,
    workspace_action,
};
use serde_json::json;
use tokio::net::TcpListener;

use crate::support::{EPOCH, Setup, daemon, until};
use crate::ws::connect;

#[derive(Default)]
struct Device {
    visible: AtomicBool,
    open: AtomicU32,
    close: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
}

struct Connection(Arc<Device>);

impl DeviceConnection for Connection {
    fn visible(&self, visible: bool) {
        self.0.visible.store(visible, SeqCst);
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.0.open.fetch_sub(1, SeqCst);
    }
}

#[tokio::test]
async fn a_paired_device_is_told_apart_and_can_be_sent_away() {
    let daemon = daemon(Setup::default()).await;
    let folder = temp_dir();
    let id = daemon.running(folder.to_str().unwrap()).await.id;
    let workspace = daemon.registry.get(&id).unwrap();
    let device = Arc::new(Device::default());
    let context = Arc::new(WorkspaceContext {
        registry: Arc::clone(&daemon.registry),
        epoch: EPOCH.to_owned(),
        command_timeout: Duration::from_secs(5),
        heartbeat: SSE_HEARTBEAT,
        lines: None,
    });
    let (served, known) = (Arc::clone(&workspace), Arc::clone(&device));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let server = serve(
        listener,
        Arc::new(move |request| {
            let known = Arc::clone(&known);
            let stream = RemoteStream {
                id: "dev_1".to_owned(),
                cookie: Some("session=renewed; HttpOnly".to_owned()),
                connect: Box::new(move |close| {
                    known.open.fetch_add(1, SeqCst);
                    *known.close.lock().unwrap() = Some(close);
                    Box::new(Connection(known))
                }),
            };
            let (context, workspace) = (Arc::clone(&context), Arc::clone(&served));
            Box::pin(async move {
                let action = request.uri().path().trim_start_matches('/').to_owned();
                workspace_action(&context, request, &workspace, &action, Some(stream))
                    .await
                    .unwrap_or_else(|error| problem_of(&error))
            })
        }),
    )
    .unwrap();

    let mut phone = connect(server.address(), "/socket", &[]).await.unwrap();
    assert_eq!(
        phone.response.headers()["set-cookie"],
        "session=renewed; HttpOnly"
    );
    phone
        .message("hello", |message| message["type"] == "stream.hello")
        .await;
    phone.send_text(r#"{"remote":{"visible":true}}"#).await;
    until("the phone is visible", || device.visible.load(SeqCst)).await;
    phone
        .send(json!({ "type": "status", "requestId": "r" }))
        .await;
    assert_eq!(phone.answer("r").await["ok"], true);
    // A stream without a name of its own has the name of the device.
    workspace.reply(
        "dev_1",
        crate::support::object(json!({ "type": "note", "text": "for you" })),
    );
    phone
        .message("the note", |message| message["text"] == "for you")
        .await;
    assert_eq!((device.open.load(SeqCst), phone.seen().len()), (1, 2));

    device.close.lock().unwrap().take().unwrap()();
    assert_eq!(phone.closed().await, 1001);
    until("the device is gone", || device.open.load(SeqCst) == 0).await;
    assert_eq!(workspace.info().clients, 0);

    let mut cut = connect(server.address(), "/socket", &[]).await.unwrap();
    until("the phone is back", || device.open.load(SeqCst) == 1).await;
    server.stop().await;
    assert_eq!(cut.closed().await, 1006);
    until("the device is gone", || device.open.load(SeqCst) == 0).await;
}
