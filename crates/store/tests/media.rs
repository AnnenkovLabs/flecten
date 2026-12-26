use std::fs;

use fl_base::hash::sha256_hex;
use fl_base::paths::session_paths;
use fl_base::testing::temp_dir;
use fl_events::queue::SerializedQueue;
use fl_events::{ImagePart, Message, UserMessage};
use fl_store::attachments::{load_session_media, restore_session_media, save_session_media};
use fl_store::queue::{load_queue, restored_queue, save_queue};
use serde_json::{Value, json};

use crate::support::{put, read_json, seed, started, text};

fn part(media_type: &str, name: &str, data: &str) -> ImagePart {
    serde_json::from_value(
        json!({ "mediaType": media_type, "name": name, "path": "/tmp/original", "data": data }),
    )
    .unwrap()
}

#[tokio::test]
async fn a_sent_file_no_longer_needs_its_original() {
    let dir = temp_dir();
    let parts = vec![
        part("image/png", "a.png", "AAEC"),
        part("application/pdf", "b.pdf", "JVBERi0="),
    ];
    let references = save_session_media(&dir, "s", parts).await.unwrap();
    let shown = serde_json::to_value(&references).unwrap();
    let id = sha256_hex(&[0, 1, 2]);
    assert_eq!(
        shown[0],
        json!({ "id": id, "mediaType": "image/png", "bytes": 3, "name": "a.png" })
    );
    let file = session_paths(&dir, "s")
        .unwrap()
        .attachments
        .join(format!("{id}.bin"));
    assert_eq!(fs::read(&file).unwrap(), [0, 1, 2]);

    let loaded = load_session_media(&dir, "s", references.clone())
        .await
        .unwrap();
    assert_eq!((&*loaded[0].data, &*loaded[1].data), ("AAEC", "JVBERi0="));
    assert_eq!(loaded[0].path.as_deref(), file.to_str());
    let user = UserMessage {
        content: "look".to_owned(),
        attachment_refs: Some(references.clone()),
        ..Default::default()
    };
    let history = vec![
        Message::user("plain".to_owned()),
        Message::User(Box::new(user)),
    ];
    let restored = restore_session_media(&dir, "s", history).await.unwrap();
    let Message::User(user) = &restored[1] else {
        panic!("a user message")
    };
    assert!(user.attachment_refs.is_none());
    assert_eq!(user.images.as_ref().unwrap().len(), 2);

    for (content, reason) in [
        (&[0, 1, 3][..], "saved checksum does not match"),
        (&[0], "saved size does not match"),
    ] {
        fs::write(&file, content).unwrap();
        let error = load_session_media(&dir, "s", references.clone())
            .await
            .unwrap_err();
        let message = format!(
            "Cannot restore attachment a.png: {reason}. Reattach the original file before continuing."
        );
        assert_eq!(error.message, message);
    }
}

#[tokio::test]
async fn attachments_have_limits_and_ids_that_are_no_paths() {
    let dir = temp_dir();
    let save = |parts: Vec<ImagePart>| save_session_media(&dir, "s", parts);
    let png = |data: &str| part("image/png", "a.png", data);
    let large = "A".repeat(14 * 1024 * 1024);
    for (parts, message) in [
        (
            vec![png("AAEC"); 6],
            "A message can have at most 5 attachments.",
        ),
        (
            vec![png("not base64!")],
            "Attachment payload is not valid base64.",
        ),
        (vec![png(&large)], "Attachment exceeds the 10 MiB limit."),
        (
            vec![part("text/html", "a", "AAEC")],
            "Unsupported attachment type: text/html",
        ),
    ] {
        assert_eq!(save(parts).await.unwrap_err().message, message);
    }
    assert!(!session_paths(&dir, "s").unwrap().attachments.exists());
    put(&dir.join("secret.bin"), "secret");
    let escape = json!([{ "id": "../../../../secret", "mediaType": "image/png", "bytes": 6 }]);
    let references = serde_json::from_value(escape).unwrap();
    load_session_media(&dir, "s", references).await.unwrap_err();
}

fn queue(items: Value) -> SerializedQueue {
    serde_json::from_value(json!({ "version": 1, "items": items })).unwrap()
}

fn item(id: &str, state: &str) -> Value {
    json!({ "id": id, "text": id, "mode": "queue", "createdAt": 1, "dispatchedAt": 2, "state": state })
}

#[tokio::test]
async fn the_queue_is_kept_until_it_is_empty() {
    let dir = temp_dir();
    let path = session_paths(&dir, "s").unwrap().queue;
    assert!(load_queue(&dir, "s").is_none());
    let saved = queue(json!([item("a", "pending")]));
    save_queue(&dir, "s", saved.clone()).await.unwrap();
    assert_eq!(load_queue(&dir, "s").unwrap(), saved);
    assert!(text(&path).ends_with("}\n"));
    assert_eq!(read_json(&path)["items"][0], item("a", "pending"));
    save_queue(&dir, "s", queue(json!([]))).await.unwrap();
    save_queue(&dir, "s", queue(json!([]))).await.unwrap();
    assert!(!path.exists());
    let twice =
        json!({ "version": 1, "items": [item("a", "pending"), item("a", "pending")] }).to_string();
    for damaged in ["{", r#"{"version":2,"items":[]}"#, &twice] {
        put(&path, damaged);
        assert!(load_queue(&dir, "s").is_none());
    }
}

#[tokio::test]
async fn a_message_that_reached_the_model_is_not_sent_again() {
    let dir = temp_dir();
    let mut sent = started("s", "one");
    sent["queueId"] = "sent".into();
    let mut steer = json!({ "type": "steer.applied", "sessionId": "s_worker", "text": "two" });
    steer["queueId"] = "steered".into();
    let worker = json!({ "type": "worker.event", "sessionId": "s", "event": steer });
    fl_events::Event::parse(worker.clone()).unwrap();
    seed(&dir, "s", &[sent, worker]);
    let all = || {
        queue(json!([
            item("sent", "sending"),
            item("steered", "sending"),
            item("next", "sending"),
            item("last", "pending")
        ]))
    };
    for (id, waits) in [
        ("s", vec!["steered", "next", "last"]),
        ("s_worker", vec!["sent", "next", "last"]),
    ] {
        save_queue(&dir, id, all()).await.unwrap();
        let restored =
            serde_json::to_value(restored_queue(&dir, id).await.unwrap().unwrap()).unwrap();
        let items = restored["items"].as_array().unwrap();
        assert_eq!(
            items
                .iter()
                .map(|item| item["id"].as_str().unwrap())
                .collect::<Vec<_>>(),
            waits
        );
        assert!(
            items
                .iter()
                .all(|item| item["state"] == "pending" && item.get("dispatchedAt").is_none())
        );
    }
    save_queue(&dir, "s", queue(json!([item("sent", "sending")])))
        .await
        .unwrap();
    assert!(restored_queue(&dir, "s").await.unwrap().is_none());
}
