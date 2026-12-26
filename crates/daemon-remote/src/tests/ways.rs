//! An added computer that is reached over more than one address.

use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::Abort;
use fl_base::testing::{TempDir, temp_dir};
use fl_computers::Network;
use fl_daemon_core::{RuntimeHandlers, RuntimeProcess};
use fl_proto_services::computers::{ComputerRouteKind, ComputerStatus};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use super::hub::{Hub, hub};
use super::support::{Remote, free_port, remote_at, until};

/// One way to a computer: a forwarder that can be cut and brought back.
struct Way {
    url: String,
    open: Arc<AtomicBool>,
    cut: Arc<Mutex<Abort>>,
}

async fn way(target: u16) -> Way {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let way = Way {
        url,
        open: Arc::new(true.into()),
        cut: Arc::default(),
    };
    let (open, cut) = (Arc::clone(&way.open), Arc::clone(&way.cut));
    tokio::spawn(async move {
        while let Ok((mut from, _)) = listener.accept().await {
            let cut = cut.lock().unwrap().clone();
            if !open.load(SeqCst) {
                continue;
            }
            tokio::spawn(async move {
                let Ok(mut to) = TcpStream::connect(("127.0.0.1", target)).await else {
                    return;
                };
                tokio::select! {
                    _ = tokio::io::copy_bidirectional(&mut from, &mut to) => {}
                    _ = cut.cancelled() => {}
                }
            });
        }
    });
    way
}

impl Way {
    fn down(&self) {
        self.open.store(false, SeqCst);
        std::mem::take(&mut *self.cut.lock().unwrap()).cancel();
    }

    fn up(&self) {
        self.open.store(true, SeqCst);
    }
}

struct Pair {
    hub: Hub,
    first: Way,
    project: String,
    peer: Remote,
    _dirs: [TempDir; 2],
}

/// This computer after it added another one over `first`; the other one tells `told`.
async fn pair(port: u16, told: String, network: Network) -> Pair {
    let dirs = [temp_dir(), temp_dir()];
    let project = fl_base::paths::add_project(&dirs[0], &dirs[1])
        .unwrap()
        .path;
    let peer = remote_at(&dirs[0], false, port, vec![told]).await;
    let first = way(port).await;
    let hub = hub(network, Arc::default());
    let url = format!("{}/pair#code={}", first.url, peer.code().await);
    let added = hub
        .ask(json!({ "type": "computers.pair", "url": url }))
        .await;
    assert_eq!(added["computer"]["status"], "online", "{added:?}");
    let project = project.to_string_lossy().into_owned();
    Pair {
        hub,
        first,
        project,
        peer,
        _dirs: dirs,
    }
}

impl Pair {
    /// Waits until the addresses of the added computer are as wanted.
    async fn routes(&self, wanted: impl Fn(&[Value]) -> bool) {
        for _ in 0..500 {
            if wanted(self.hub.listed().await["routes"].as_array().unwrap()) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the addresses did not change in time");
    }

    async fn knows_both(&self) {
        self.routes(|routes| routes.len() == 2).await;
    }

    async fn on_told_way(&self) {
        let is_used = |route: &Value| route["active"] == true && route["learned"] == true;
        self.routes(|routes| routes.iter().any(is_used)).await;
    }

    async fn end(self) {
        self.hub.computers.stop().await;
        self.peer.control.stop().await;
    }
}

/// A folder over there, with the answers it gave.
#[derive(Default)]
struct Answers(Mutex<Vec<String>>);

impl RuntimeHandlers for Answers {
    fn line(&self, line: &str) {
        let message: Value = serde_json::from_str(line).unwrap();
        self.0
            .lock()
            .unwrap()
            .extend(message["requestId"].as_str().map(str::to_owned));
    }
    fn oversize(&self) {}
    fn stderr(&self, _: &str) {}
    fn exit(&self, _: Option<i32>, _: Option<&str>) {}
}

struct Folder {
    answers: Arc<Answers>,
    runtime: Arc<dyn RuntimeProcess>,
}

impl Folder {
    fn open(pair: &Pair) -> Self {
        let id = pair.hub.computers.connections()[0].id().to_owned();
        let answers = Arc::<Answers>::default();
        let spawn = pair.hub.computers.spawner(&id).unwrap();
        let runtime = spawn(&pair.project, false, answers.clone()).unwrap();
        Self { answers, runtime }
    }

    async fn say(&self, id: &str) {
        self.runtime
            .send(&json!({ "type": "status", "requestId": id }).to_string());
        let answered = || {
            self.answers
                .0
                .lock()
                .unwrap()
                .iter()
                .any(|known| known == id)
        };
        until("the folder answers", answered).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_dead_way_is_replaced_by_a_told_one_and_every_answer_comes_once() {
    let port = free_port();
    let spare = way(port).await;
    let pair = pair(port, spare.url.clone(), Network::default()).await;
    pair.knows_both().await;
    let folder = Folder::open(&pair);
    folder.say("a").await;
    pair.first.down();
    folder.say("b").await;
    pair.on_told_way().await;
    folder.say("c").await;
    assert_eq!(*folder.answers.0.lock().unwrap(), ["a", "b", "c"]);
    pair.end().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_better_way_takes_over_while_the_computer_stays_online() {
    let port = free_port();
    let spare = way(port).await;
    spare.down();
    let better = spare.url.clone();
    let network = Network {
        better: Some(Duration::from_millis(200)),
        kind: Some(Arc::new(move |url| {
            if url == better {
                ComputerRouteKind::Local
            } else {
                ComputerRouteKind::Internet
            }
        })),
        send: None,
    };
    let pair = pair(port, spare.url.clone(), network).await;
    let folder = Folder::open(&pair);
    folder.say("a").await;
    pair.hub.statuses.lock().unwrap().clear();
    spare.up();
    pair.on_told_way().await;
    pair.first.down();
    folder.say("b").await;
    assert_eq!(*folder.answers.0.lock().unwrap(), ["a", "b"]);
    let statuses = pair.hub.statuses.lock().unwrap().clone();
    assert!(
        statuses.iter().all(|status| status == "online"),
        "{statuses:?}"
    );
    pair.end().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stranger_at_a_told_address_is_asked_for_a_proof_and_never_gets_the_secret() {
    let stranger = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let told = format!("http://{}", stranger.local_addr().unwrap());
    let asked = Arc::<Mutex<Vec<String>>>::default();
    let seen = Arc::clone(&asked);
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = stranger.accept().await {
            let mut head = vec![0; 8192];
            let read = socket.read(&mut head).await.unwrap_or(0);
            let head = String::from_utf8_lossy(&head[..read]).to_lowercase();
            seen.lock().unwrap().push(head);
            let body = json!({ "proof": "0".repeat(64) }).to_string();
            let head = "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\nconnection: close";
            let reply = format!("{head}\r\ncontent-length: {}\r\n\r\n{body}", body.len());
            let _ = socket.write_all(reply.as_bytes()).await;
        }
    });
    let pair = pair(free_port(), told, Network::default()).await;
    pair.knows_both().await;
    pair.first.down();
    until("the stranger was asked twice", || {
        asked.lock().unwrap().len() >= 2
    })
    .await;
    for request in &*asked.lock().unwrap() {
        assert!(
            request.starts_with("post /api/proof ") && !request.contains("cookie"),
            "{request}"
        );
    }
    assert_ne!(
        pair.hub.computers.connections()[0].status(),
        ComputerStatus::Online
    );
    pair.end().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_known_computer_is_refused_and_its_folders_are_saved_and_forgotten_with_it() {
    let port = free_port();
    let spare = way(port).await;
    let pair = pair(port, spare.url.clone(), Network::default()).await;
    let url = format!("{}/pair#code={}", pair.first.url, pair.peer.code().await);
    let ask = async |command: Value| Value::Object(pair.hub.ask(command).await);
    let again = ask(json!({ "type": "computers.pair", "url": url })).await;
    assert_eq!(
        (&again["ok"], &again["code"]),
        (&json!(false), &json!("known")),
        "{again}"
    );

    let id = pair.hub.listed().await["id"].clone();
    let listed = ask(json!({ "type": "computers.folders", "id": id, "path": pair.project })).await;
    assert_eq!(listed["ok"], true, "{listed}");
    let child = std::path::Path::new(&pair.project).join("child");
    std::fs::create_dir(&child).unwrap();
    let add = json!({ "type": "computers.projects.add", "id": id, "path": child });
    let added = ask(add).await;
    assert_eq!(added["ok"], true, "{added}");
    assert_eq!(
        ask(json!({ "type": "computers.remove", "id": id })).await["ok"],
        true
    );
    assert_eq!(
        ask(json!({ "type": "computers.list" })).await["computers"],
        json!([])
    );
    assert!(pair.hub.computers.connections().is_empty());
    pair.end().await;
}
