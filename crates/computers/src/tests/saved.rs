//! What is kept about the added computers.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::testing::temp_dir;
use fl_proto_services::computers::{ComputerProject, ComputerRouteKind};
use serde_json::{Value, json};

use crate::connection::Connection;
use crate::led_store::LedStore;
use crate::routes::{Network, way_key, ways};
use crate::store::{ComputerStore, Log, SavedComputer, SavedRoute};
use crate::wake::{Sender, wake_up};

const ID: &str = "pc_0123456789abcdef";

/// A computer as the first version wrote it, with changes.
fn saved(patch: Value) -> SavedComputer {
    let mut saved = json!({
        "id": ID, "name": "Studio", "named": true, "deviceId": "d", "version": "0.2.0",
        "route": { "kind": "link", "url": "http://127.0.0.1:1" }, "platform": "linux",
        "lastSeenAt": null,
    });
    saved
        .as_object_mut()
        .unwrap()
        .extend(patch.as_object().unwrap().clone());
    serde_json::from_value(saved).unwrap()
}

fn silent() -> Log {
    Arc::new(|_| {})
}

#[tokio::test]
async fn a_saved_computer_and_its_secret_survive_a_restart() {
    let dir = temp_dir();
    let store = ComputerStore::new(&dir, silent()).unwrap();
    let route = SavedRoute::Ssh {
        host: "studio".to_owned(),
        port: 4318,
    };
    let saved = SavedComputer {
        route,
        ..saved(json!({}))
    };
    let secret = Some("d.secret".to_owned());
    store.save(saved.clone(), secret).await.unwrap();
    let again = ComputerStore::new(&dir, silent()).unwrap().entries();
    assert_eq!(again.len(), 1);
    assert_eq!(again[0].saved, saved);
    assert_eq!(again[0].secret, "d.secret");
    store.remove(&saved.id).await.unwrap();
    assert!(
        ComputerStore::new(&dir, silent())
            .unwrap()
            .entries()
            .is_empty()
    );
}

#[test]
fn a_secret_paired_over_https_or_ssh_never_travels_over_plain_http() {
    let told = ["http://192.168.1.5:4318", "https://studio.tail.ts.net:8443"];
    let used = |route: Value| {
        let saved = saved(json!({ "route": route, "addresses": told }));
        let ways = ways(&saved, &Network::default());
        ways.iter()
            .map(|way| way_key(way).to_owned())
            .collect::<Vec<_>>()
    };
    let https = "https://studio.example.com";
    assert_eq!(
        used(json!({ "kind": "link", "url": https })),
        [told[1], https]
    );
    assert_eq!(
        used(json!({ "kind": "ssh", "host": "studio", "port": 4318 })),
        [told[1], "ssh"]
    );
    let plain = used(json!({ "kind": "link", "url": "http://studio.local:4318" }));
    assert!(plain.iter().any(|url| url == told[0]), "{plain:?}");
}

#[tokio::test]
async fn a_sleeping_computer_of_the_local_network_is_woken() {
    let mac = "aa:bb:cc:dd:ee:ff";
    let last =
        |kind: ComputerRouteKind| json!({ "macs": [mac], "last": { "kind": kind, "key": "k" } });
    assert!(Connection::wakeable(&saved(last(ComputerRouteKind::Lan))));
    assert!(!Connection::wakeable(&saved(last(
        ComputerRouteKind::Internet
    ))));
    assert!(!Connection::wakeable(&saved(json!({}))));

    let sent = Arc::<Mutex<Vec<_>>>::default();
    let log = Arc::clone(&sent);
    let send: Sender = Arc::new(move |packet, address, port| {
        log.lock()
            .unwrap()
            .push((packet, address.to_string(), port));
        Box::pin(async { Ok(()) })
    });
    wake_up(&[mac.to_owned()], Some(&send)).await.unwrap();
    let packet = [
        vec![0xff; 6],
        [0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff].repeat(16),
    ]
    .concat();
    let sent = sent.lock().unwrap();
    let everywhere = sent
        .iter()
        .filter(|(_, address, _)| address == "255.255.255.255");
    let mut ports: Vec<_> = everywhere.map(|(_, _, port)| *port).collect();
    ports.sort_unstable();
    assert_eq!(ports, [7, 9]);
    assert!(sent.iter().all(|(bytes, ..)| *bytes == packet));
}

#[tokio::test]
async fn a_folder_list_is_written_when_it_changed_and_a_waiting_one_when_the_connection_goes() {
    let dir = temp_dir();
    let store = ComputerStore::new(&dir, silent()).unwrap();
    store
        .save(saved(json!({})), Some("d.key".to_owned()))
        .await
        .unwrap();
    let folder = |name: &str| -> Vec<ComputerProject> {
        let folder = json!({
            "path": format!("/{name}"), "projectRoot": null, "name": name, "trust": "trusted",
            "sessions": [],
        });
        vec![serde_json::from_value(folder).unwrap()]
    };
    let file = dir.join(format!("computers/{ID}.json"));
    let has = |name: &str| {
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        text.contains(&format!("\"{name}\""))
    };
    let written = async |name: &str| {
        for _ in 0..500 {
            if has(name) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("{name} was not written in time");
    };
    store.keep_projects(ID, folder("one"));
    store.keep_projects(ID, folder("two"));
    written("one").await;
    assert!(!has("two"), "one write a minute");
    store.flush_projects(ID);
    written("two").await;
    store.stop().await;

    // Both are as they were read, so nothing is written again.
    let again = ComputerStore::new(&dir, silent()).unwrap();
    assert_eq!(again.entries().len(), 1);
    let list = dir.join("computers/computers.json");
    let times = || [&file, &list].map(|path| std::fs::metadata(path).unwrap().modified().unwrap());
    let before = times();
    tokio::time::sleep(Duration::from_millis(20)).await;
    again.keep_projects(ID, folder("two"));
    again.save(saved(json!({})), None).await.unwrap();
    again.stop().await;
    assert_eq!(times(), before);
}

#[tokio::test]
async fn led_chats_that_cannot_be_written_are_told() {
    let dir = temp_dir();
    let store = LedStore::new(&dir, silent());
    // A folder where the file goes.
    std::fs::create_dir_all(dir.join("computers/led.json")).unwrap();
    let kept = store.keep_folder("pc", "/here", "/there".to_owned());
    assert!(kept.await.is_err());
}

#[test]
fn an_unreadable_led_list_is_kept_aside() {
    let dir = temp_dir();
    std::fs::create_dir_all(dir.join("computers")).unwrap();
    std::fs::write(dir.join("computers/led.json"), "{broken").unwrap();
    let store = LedStore::new(&dir, Arc::new(|_| {}));
    assert!(store.chats().is_empty());
    let kept: Vec<_> = std::fs::read_dir(dir.join("computers"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    assert!(kept[0].starts_with("led.json.invalid-"), "{kept:?}");
}
