use std::sync::{Arc, Mutex};

use fl_base::BoxFuture;
use fl_base::json::JsonObject;
use fl_base::testing::temp_dir;
use fl_daemon_core::{LinesWorkspace, Workspace};
use fl_ports::{OnDrop, Subscription};
use serde_json::{Value, json};

use crate::support::{Setup, daemon, object, until};
use crate::ws::open;

type Listener = Arc<dyn Fn(&JsonObject) + Send + Sync>;

/// A home that opens when it is needed.
#[derive(Default)]
struct Home {
    /// What `wake` opens.
    asleep: Mutex<Option<Arc<Workspace>>>,
    awake: Arc<Mutex<Option<Arc<Workspace>>>>,
    listeners: Arc<Mutex<Vec<Listener>>>,
}

impl LinesWorkspace for Home {
    fn current(&self) -> Option<Arc<Workspace>> {
        self.awake.lock().unwrap().clone()
    }

    fn can_wake(&self) -> bool {
        self.asleep.lock().unwrap().is_some()
    }

    fn wake(&self) -> BoxFuture<'static, Option<Arc<Workspace>>> {
        let (home, awake) = (self.asleep.lock().unwrap().clone(), Arc::clone(&self.awake));
        Box::pin(async move {
            awake.lock().unwrap().clone_from(&home);
            home
        })
    }

    fn listen(&self, listener: Listener) -> Subscription {
        self.listeners.lock().unwrap().push(listener);
        let listeners = Arc::clone(&self.listeners);
        OnDrop::new(Box::new(move || listeners.lock().unwrap().clear()))
    }

    fn templates(&self) -> Vec<Value> {
        vec![json!({ "id": "github", "watches": [] })]
    }
}

#[tokio::test]
async fn commands_of_lines_go_to_its_home_whichever_workspace_they_were_sent_to() {
    let home = Arc::new(Home::default());
    let (folder, lines) = (temp_dir(), temp_dir());
    let setup = Setup {
        home: Some(lines.to_str().unwrap().to_owned()),
        lines: Some(Arc::clone(&home) as Arc<dyn LinesWorkspace>),
        ..Setup::default()
    };
    let daemon = daemon(setup).await;
    let id = daemon.running(folder.to_str().unwrap()).await.id;
    let mut socket = open(&daemon, &id, "?client=client-a").await;

    // Lines is off here: the runtime of the folder says so itself.
    socket
        .send(json!({ "type": "lines.state", "requestId": "off" }))
        .await;
    assert_eq!(socket.answer("off").await["echo"], "lines.state");

    let lines = daemon.running(lines.to_str().unwrap()).await.id;
    *home.asleep.lock().unwrap() = daemon.registry.get(&lines);
    socket
        .send(json!({ "type": "lines.state", "requestId": "empty" }))
        .await;
    let mut empty = socket.answer("empty").await;
    assert!(empty["rhythm"]["updatedAt"].take().is_string());
    let day = |day| json!({ "day": day, "activeDays": 0, "restFrom": null, "restTo": null, "spreadMinutes": 0 });
    assert_eq!(
        empty,
        json!({
            "type": "response", "requestId": "empty", "ok": true,
            "settings": { "enabled": true, "quietHours": null, "digestTime": null, "awareness": true },
            "paused": false, "lines": [],
            "rhythm": {
                "days": [day(0), day(1), day(2), day(3), day(4), day(5), day(6)],
                "daysObserved": 0, "updatedAt": null, "regular": true,
            },
            "presence": {
                "state": "around", "device": null, "lastActiveAt": null, "expectedBackAt": null,
            },
            "inbox": [], "templates": [{ "id": "github", "watches": [] }], "plugins": [], "snoozes": [],
        })
    );
    assert!(home.current().is_none());

    // The first command that needs the home opens it, and the states of Lines follow.
    for id in ["read", "again"] {
        socket
            .send(json!({ "type": "lines.read", "requestId": id }))
            .await;
        assert_eq!(socket.answer(id).await["echo"], "lines.read");
    }
    assert_eq!(home.listeners.lock().unwrap().len(), 1);
    let tell = Arc::clone(&home.listeners.lock().unwrap()[0]);
    tell(&object(json!({ "type": "lines.push", "text": "news" })));
    socket
        .message("news", |message| message["text"] == "news")
        .await;
    // The home itself does not show its pushes, and its own commands stay in it.
    let mut own = open(&daemon, &lines, "").await;
    let push = json!({ "type": "lines.push", "text": "hidden" });
    own.send(json!({ "type": "lines.read", "requestId": "own", "fake": "write", "message": push }))
        .await;
    assert_eq!(own.answer("own").await["ok"], true);
    assert_eq!(own.seen(), ["own"]);
    socket.close(4000).await;
    until("nobody listens", || {
        home.listeners.lock().unwrap().is_empty()
    })
    .await;
}
