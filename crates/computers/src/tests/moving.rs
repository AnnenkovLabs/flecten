//! Moves against runtimes that only answer.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::testing::{TempDir, temp_dir};
use fl_base::{Abort, BoxFuture, Result};
use fl_proto_services::computers::ComputerStatus;
use serde_json::{Value, json};
use tokio::sync::watch;

use crate::connection::{Connection, ConnectionOptions};
use crate::move_host::{Folder, MoveHost, Peers};
use crate::move_run::MoveRun;
use crate::move_store::{Journal, MoveStore};
use crate::routes::Network;
use crate::store::{ComputerStore, Entry};

const THERE: &str = "pc_0123456789abcdef";

/// The command type whose answer waits, and for what. Everything else is answered at once.
type Held = Option<(&'static str, watch::Receiver<Option<Value>>)>;

/// One added computer, as long as it is in the list, and folders that write down what they hear.
#[derive(Default)]
struct Runtimes {
    there: Mutex<Option<Arc<Connection>>>,
    asked: Mutex<Vec<Value>>,
    refuse_first_settle: bool,
    held: Held,
}

impl Runtimes {
    fn heard(&self, kind: &str) -> Vec<Value> {
        let asked = self.asked.lock().unwrap();
        let same = |command: &&Value| command["type"] == kind;
        asked.iter().filter(same).cloned().collect()
    }
}

impl Peers for Runtimes {
    fn connection(&self, _: &str) -> Option<Arc<Connection>> {
        self.there.lock().unwrap().clone()
    }

    fn request(
        &self,
        _: Option<&str>,
        _: &Folder,
        command: Value,
        _: Duration,
    ) -> BoxFuture<'static, Result<String>> {
        let kind = command["type"].as_str().unwrap_or_default().to_owned();
        self.asked.lock().unwrap().push(command);
        if let Some((held, answer)) = &self.held
            && *held == kind
        {
            let mut answer = answer.clone();
            return Box::pin(async move {
                let answer = answer.wait_for(Option::is_some).await.unwrap().clone();
                Ok(answer.unwrap().to_string())
            });
        }
        let is_refused = kind == "chat.move.settle"
            && self.refuse_first_settle
            && self.heard("chat.move.settle").len() == 1;
        let mut reply = json!({ "ok": !is_refused, "commits": [], "known": [] });
        if kind == "chat.move.landed" {
            reply["landed"] = landed();
        }
        Box::pin(std::future::ready(Ok(reply.to_string())))
    }
}

struct Moving {
    runtimes: Arc<Runtimes>,
    host: Arc<MoveHost>,
    run: Arc<MoveRun>,
    _dir: TempDir,
}

/// A move from here to `THERE`, which is in the list and online unless `is_listed` says no.
fn moving(patch: Value, runtimes: Runtimes, is_listed: bool) -> Moving {
    let dir = temp_dir();
    if is_listed {
        *runtimes.there.lock().unwrap() = Some(online(&dir));
    }
    let runtimes = Arc::new(runtimes);
    let host = Arc::new(MoveHost {
        profile: dir.to_path_buf(),
        stop: Abort::new(),
        peers: runtimes.clone(),
        store: MoveStore::new(&dir, Arc::new(|_| {})),
        changed: Box::new(|| {}),
        refresh: Box::new(|| {}),
    });
    let run = MoveRun::new(Arc::clone(&host), journal(patch));
    Moving {
        runtimes,
        host,
        run,
        _dir: dir,
    }
}

fn online(dir: &TempDir) -> Arc<Connection> {
    let saved = json!({
        "id": THERE, "name": "there", "named": true, "deviceId": "d", "version": null,
        "route": { "kind": "link", "url": "http://127.0.0.1:1" }, "platform": null,
        "lastSeenAt": null,
    });
    let entry = Entry {
        saved: serde_json::from_value(saved).unwrap(),
        secret: "d.key".to_owned(),
        projects: Vec::new(),
    };
    let connection = Connection::new(
        entry,
        ConnectionOptions {
            epoch: "here".to_owned(),
            env: Arc::default(),
            store: ComputerStore::new(dir, Arc::new(|_| {})).unwrap(),
            network: Network::default(),
            changed: Arc::new(|| {}),
            log: Arc::new(|_| {}),
        },
    );
    connection.set(ComputerStatus::Online, None);
    connection
}

fn journal(patch: Value) -> Journal {
    let mut journal = json!({
        "id": "mv_0123456789abcdef", "sessionId": "s", "title": "t",
        "from": { "location": null, "name": "here", "cwd": "/from" },
        "to": { "location": THERE, "name": "there", "cwd": "/to" },
        "state": "moving", "phase": "packing", "bytes": 0, "total": 0,
        "error": null, "detail": null, "startedAt": "2026-01-01T00:00:00.000Z",
        "landed": null, "include": [], "projectless": { "from": false, "to": false },
        "newFolder": false, "manifest": null, "taking": false, "owes": false,
        "finishedAt": null,
    });
    let fields = journal.as_object_mut().unwrap();
    fields.extend(patch.as_object().unwrap().clone());
    serde_json::from_value(journal).unwrap()
}

fn manifest() -> Value {
    json!({
        "version": 1, "id": "mv_0123456789abcdef", "sessionId": "s", "title": "t", "git": null,
        "from": { "name": "here", "cwd": "/from" },
        "files": [{ "name": "chat.bundle", "bytes": 10, "sha256": "a".repeat(64) }],
    })
}

fn landed() -> Value {
    json!({
        "id": "mv_0123456789abcdef", "sessionId": "s", "cwd": "/to", "folder": "/to",
        "branch": null, "place": "folder", "at": "2026-01-01T00:00:00.000Z",
    })
}

impl Moving {
    fn start(&self) -> tokio::task::JoinHandle<()> {
        let run = Arc::clone(&self.run);
        tokio::spawn(async move { run.run().await.unwrap() })
    }

    async fn heard(&self, kind: &str) {
        while self.runtimes.heard(kind).is_empty() {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    }

    /// Takes the other computer off the list.
    fn remove(&self) {
        self.runtimes.there.lock().unwrap().take();
        self.run.removed(THERE);
    }

    fn outcomes(&self) -> Vec<Value> {
        let settled = self.runtimes.heard("chat.move.settle");
        settled
            .iter()
            .map(|command| command["outcome"].clone())
            .collect()
    }

    /// The state, the error and whether the other computer still has to hear of the end.
    fn end(&self) -> (Value, Value, bool) {
        let owes = self.run.journal().owes;
        let mut told = serde_json::to_value(&self.run.journal().mv).unwrap();
        (told["state"].take(), told["error"].take(), owes)
    }
}

fn failed(error: &str) -> (Value, Value, bool) {
    (json!("failed"), json!(error), false)
}

#[tokio::test(start_paused = true)]
async fn a_move_to_a_computer_that_left_the_list_gives_the_chat_back_after_a_restart() {
    for phase in ["packing", "sending", "landing"] {
        let runtimes = Runtimes {
            refuse_first_settle: true,
            ..Runtimes::default()
        };
        let patch = json!({ "phase": phase, "manifest": manifest(), "newFolder": true });
        let moving = moving(patch, runtimes, false);
        moving.start().await.unwrap();
        // The first answer refuses, so it is asked again.
        assert_eq!(moving.outcomes(), ["stayed", "stayed"], "{phase}");
        assert_eq!(moving.runtimes.asked.lock().unwrap().len(), 2, "{phase}");
        assert_eq!(moving.end(), failed("offline"), "{phase}");
        let kept = moving.host.store.load().await;
        assert!(kept.len() == 1 && kept[0].finished_at.is_some());
    }
}

#[tokio::test(start_paused = true)]
async fn a_target_removed_while_packing_waits_for_the_end_of_packing() {
    let (answer, held) = watch::channel(None);
    let runtimes = Runtimes {
        refuse_first_settle: true,
        held: Some(("chat.move.pack", held)),
        ..Runtimes::default()
    };
    let moving = moving(json!({}), runtimes, true);
    let run = moving.start();
    moving.heard("chat.move.pack").await;
    moving.remove();
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(moving.outcomes().is_empty());
    answer.send_replace(Some(
        json!({ "ok": false, "code": "failed", "error": "disk full" }),
    ));
    run.await.unwrap();
    assert_eq!(moving.outcomes(), ["stayed", "stayed"]);
    let (state, _, owes) = moving.end();
    assert_eq!((state, owes), (json!("failed"), false));
}

#[tokio::test(start_paused = true)]
async fn a_target_removed_while_sending_gives_the_chat_back() {
    let patch = json!({ "phase": "sending", "manifest": manifest() });
    let moving = moving(patch, Runtimes::default(), true);
    let run = moving.start();
    tokio::time::sleep(Duration::from_millis(500)).await;
    moving.remove();
    run.await.unwrap();
    assert_eq!(moving.outcomes(), ["stayed"]);
    assert_eq!(moving.end(), failed("offline"));
}

#[tokio::test(start_paused = true)]
async fn a_target_removed_while_finishing_still_marks_the_chat_as_gone() {
    let (answer, held) = watch::channel(None);
    let runtimes = Runtimes {
        held: Some(("chat.move.settle", held)),
        ..Runtimes::default()
    };
    let patch = json!({ "phase": "finishing", "manifest": manifest(), "landed": landed() });
    let moving = moving(patch, runtimes, true);
    let run = moving.start();
    moving.heard("chat.move.settle").await;
    moving.remove();
    answer.send_replace(Some(json!({ "ok": true })));
    run.await.unwrap();
    let settled = moving.runtimes.heard("chat.move.settle");
    assert_eq!(settled.len(), 1);
    assert_eq!(
        (&settled[0]["outcome"], &settled[0]["to"]["location"]),
        (&json!("left"), &json!(THERE))
    );
    assert_eq!(moving.end(), (json!("done"), Value::Null, false));
}

#[tokio::test(start_paused = true)]
async fn a_landing_whose_reply_was_lost_is_asked_about_and_not_sent_twice() {
    let patch = json!({ "phase": "landing", "manifest": manifest() });
    let moving = moving(patch, Runtimes::default(), true);
    moving.start().await.unwrap();
    assert!(moving.runtimes.heard("chat.move.land").is_empty());
    assert_eq!(moving.outcomes(), ["left"]);
    assert_eq!(moving.end(), (json!("done"), Value::Null, false));
}
