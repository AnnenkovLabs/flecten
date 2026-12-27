use std::path::PathBuf;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use crate::provider::{Provider, Turn, serve};
use crate::support::{CHAT, Home, Sidecar};

pub const PNG: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
const PDF: &[u8] = b"%PDF-1.4\noriginal-pdf-data\n";
const WAV: &[u8] = b"RIFF\0\0\0\0WAVE-original-audio-data";
const FILES: [&str; 4] = ["image.png", "document.pdf", "audio.wav", "notes.txt"];

fn home(provider: &Provider) -> Home {
    let home = Home::with(provider, |config| {
        let model = json!({ "context": 128_000, "output": 1024,
            "modalities": { "input": ["text", "image", "pdf", "audio"] } });
        config["providers"]["test"]["models"] = json!({ "m": model, "next": model });
        config["providers"]["legacy"] = json!({ "protocol": "anthropic-messages", "baseUrl": provider.url,
            "models": { "m": model } });
    });
    let image = STANDARD.decode(PNG).unwrap();
    for (name, bytes) in FILES
        .iter()
        .zip([image.as_slice(), PDF, WAV, b"original-text-data"])
    {
        std::fs::write(home.project.join(name), bytes).unwrap();
    }
    home
}

fn chat(home: &Home, id: &str) -> PathBuf {
    home.project.join(".flecten/sessions").join(id)
}

fn picture() -> Value {
    json!({ "type": "image_url", "image_url": { "url": format!("data:image/png;base64,{PNG}") } })
}

fn has_the_originals(request: &Value) {
    let text = request.to_string();
    let pdf = format!("data:application/pdf;base64,{}", STANDARD.encode(PDF));
    for part in [
        &format!("data:image/png;base64,{PNG}"),
        &pdf,
        &STANDARD.encode(WAV),
        "original-text-data",
    ] {
        assert!(text.contains(part), "{part} is missing");
    }
    assert!(!text.contains("replacement-data"));
}

/// The parts of the message with these words, with the note about its time cut from the texts.
fn parts(request: &Value, words: &str) -> Vec<Value> {
    let messages = request["messages"].as_array().unwrap();
    let is_it = |m: &&Value| m["role"] == "user" && m["content"].to_string().contains(words);
    messages.iter().find(is_it).unwrap()["content"]
        .as_array()
        .unwrap()
        .clone()
}

async fn history(sidecar: &mut Sidecar, id: &str) -> Value {
    sidecar
        .get(json!({ "type": "sessions.get", "id": id }))
        .await
}

fn of_type<'a>(history: &'a Value, kind: &str) -> Vec<&'a Value> {
    history["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|event| event["type"] == kind)
        .collect()
}

#[tokio::test]
async fn files_stay_as_they_were_sent_through_a_summary_a_restart_another_model_and_a_copy() {
    let long: String = (0..3000)
        .map(|n| format!("note-{n}: prior answer detail. "))
        .collect();
    let provider = serve(vec![Turn::Text(long.leak())]).await;
    let home = home(&provider);
    let mut sidecar = home.start();
    sidecar.run(CHAT, "older request").await;
    let sent = sidecar
        .run_with(CHAT, "Keep  exact\n", json!({ "attachments": FILES }))
        .await;
    assert_eq!(sent["stopReason"], "end", "{sent}");
    has_the_originals(&provider.last());
    let compacted = sidecar
        .get(json!({ "type": "context.compact", "sessionId": CHAT }))
        .await;
    assert_eq!(compacted["compacted"], true, "{compacted}");
    let saved = history(&mut sidecar, CHAT).await;
    let started = of_type(&saved, "session.started");
    let started = started
        .iter()
        .find(|event| event["prompt"] == "Keep  exact\n")
        .unwrap();
    assert_eq!(started["attachments"].as_array().unwrap().len(), 3);
    let journal = std::fs::read_to_string(chat(&home, CHAT).join("events.jsonl")).unwrap();
    for text in [saved.to_string(), journal] {
        for bytes in [PNG.to_owned(), STANDARD.encode(PDF), STANDARD.encode(WAV)] {
            assert!(!text.contains(&bytes));
        }
    }
    let kept: Vec<_> = std::fs::read_dir(chat(&home, CHAT).join("attachments"))
        .unwrap()
        .flatten()
        .collect();
    assert_eq!(kept.len(), 3);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(
            kept[0].metadata().unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    sidecar.end().await;

    std::fs::write(home.project.join("image.png"), "replacement-data").unwrap();
    std::fs::write(home.project.join("notes.txt"), "replacement-data").unwrap();
    std::fs::remove_file(home.project.join("document.pdf")).unwrap();
    std::fs::remove_file(home.project.join("audio.wav")).unwrap();
    let mut sidecar = home.start();
    sidecar
        .get(json!({ "type": "model.set", "sessionId": CHAT, "provider": "test", "model": "next" }))
        .await;
    sidecar.run(CHAT, "Continue").await;
    assert_eq!(provider.last()["model"], "next");
    has_the_originals(&provider.last());
    let copy = sidecar
        .get(json!({ "type": "sessions.fork", "id": CHAT }))
        .await;
    let copy = copy["session"]["id"].as_str().unwrap().to_owned();
    sidecar.run(&copy, "Continue the copy").await;
    has_the_originals(&provider.last());
    sidecar.end().await;
}

#[tokio::test]
async fn files_of_a_waiting_message_are_those_of_the_moment_it_was_written() {
    let provider = serve(Vec::new()).await;
    let home = home(&provider);
    let mut sidecar = home.start();
    sidecar.run(CHAT, "start").await;
    let waiting = json!({ "type": "steer", "sessionId": CHAT, "text": "queued @image.png media",
        "inlineImages": [{ "start": 7, "path": "image.png", "label": "Image 1" }], "attachments": FILES });
    sidecar.get(waiting).await;
    let queue = std::fs::read_to_string(chat(&home, CHAT).join("queue.json")).unwrap();
    assert!(queue.contains("attachmentSnapshot") && !queue.contains(PNG));
    sidecar.end().await;
    for name in FILES {
        std::fs::write(home.project.join(name), "replacement-data").unwrap();
    }
    let mut sidecar = home.start();
    sidecar.run(CHAT, "continue").await;
    let request = provider.last();
    has_the_originals(&request);
    let parts = parts(&request, "queued Image 1:");
    assert_eq!(parts[1], picture());
    assert!(parts[2]["text"].as_str().unwrap().contains(" media"));
    assert_eq!(
        (&parts[3]["type"], &parts[4]["type"]),
        (&json!("file"), &json!("input_audio"))
    );
    let saved = history(&mut sidecar, CHAT).await;
    assert_eq!(
        of_type(&saved, "steer.applied")[0]["attachments"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    sidecar.end().await;
}

#[tokio::test]
async fn equal_pictures_keep_their_places_and_labels_through_an_edit() {
    let provider = serve(Vec::new()).await;
    let home = home(&provider);
    let image = STANDARD.decode(PNG).unwrap();
    std::fs::write(home.project.join("copy.png"), &image).unwrap();
    let mut sidecar = home.start();
    let prompt = "Compare @copy.png with @image.png please  \n";
    let at = |text: &str, name: &str| text.find(name).unwrap();
    let chips = json!([
        { "start": at(prompt, "@image.png"), "path": "image.png", "label": "Image 1" },
        { "start": at(prompt, "@copy.png"), "path": "copy.png", "label": "Image 2" }
    ]);
    let media = json!({ "attachments": ["image.png", "copy.png"], "inlineImages": chips });
    sidecar.run_with(CHAT, prompt, media).await;
    let texts = |request: &Value, words: &str| -> Vec<String> {
        parts(request, words)
            .iter()
            .map(|part| {
                part["text"].as_str().map_or_else(
                    || {
                        assert_eq!(*part, picture());
                        "picture".to_owned()
                    },
                    |text| text.lines().next().unwrap_or_default().to_owned(),
                )
            })
            .collect()
    };
    let shown = texts(&provider.last(), "Compare");
    assert_eq!(
        shown,
        [
            "Compare Image 2:",
            "picture",
            " with Image 1:",
            "picture",
            " please  "
        ]
    );
    let before = history(&mut sidecar, CHAT).await;
    assert_eq!(of_type(&before, "session.started")[0]["prompt"], prompt);
    let version = &before["messageVersions"][0];
    let labels = |version: &Value| -> Vec<Value> {
        version["attachments"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["inlineImageLabels"].clone())
            .collect()
    };
    assert_eq!(labels(version), [json!(["Image 1"]), json!(["Image 2"])]);
    let kept = || {
        std::fs::read_dir(chat(&home, CHAT).join("attachments"))
            .unwrap()
            .count()
    };
    assert_eq!(kept(), 1);

    std::fs::remove_file(home.project.join("copy.png")).unwrap();
    std::fs::remove_file(home.project.join("image.png")).unwrap();
    std::fs::write(home.project.join("third.png"), &image).unwrap();
    let revised = "Now @image.png then @copy.png then @third.png again";
    let retained: Vec<Value> = version["attachments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["id"].clone())
        .collect();
    // An older window may send a label that is already taken.
    let edit = json!({ "type": "sessions.edit", "id": CHAT, "messageId": version["messageId"], "text": revised,
        "retainedAttachments": retained, "attachments": ["third.png"], "acknowledgeOnly": true,
        "inlineImages": [{ "start": at(revised, "@third.png"), "path": "third.png", "label": "Image 1" }] });
    sidecar.get(edit).await;
    sidecar.finished(CHAT).await;
    let edited = [
        "Now Image 1:",
        "picture",
        " then Image 2:",
        "picture",
        " then Image 3:",
        "picture",
        " again",
    ];
    assert_eq!(texts(&provider.last(), "Now"), edited);
    let after = history(&mut sidecar, CHAT).await;
    let wanted = [json!(["Image 1"]), json!(["Image 2"]), json!(["Image 3"])];
    assert_eq!(labels(&after["messageVersions"][0]), wanted);
    assert_eq!(of_type(&after, "session.started")[0]["prompt"], revised);
    assert_eq!(kept(), 1);
    sidecar.run(CHAT, "continue").await;
    assert_eq!(texts(&provider.last(), "Now"), edited);
    sidecar.end().await;
}

#[tokio::test]
async fn a_saved_file_that_cannot_be_sent_or_is_gone_is_told() {
    let provider = serve(Vec::new()).await;
    let home = home(&provider);
    let mut sidecar = home.start();
    sidecar
        .run_with(CHAT, "listen", json!({ "attachments": ["audio.wav"] }))
        .await;
    sidecar
        .get(json!({ "type": "model.set", "sessionId": CHAT, "provider": "legacy", "model": "m" }))
        .await;
    let before = provider.requests.lock().unwrap().len();
    let result = sidecar.run(CHAT, "continue").await;
    assert_eq!(result["stopReason"], "error");
    assert!(
        result["summary"]
            .as_str()
            .unwrap()
            .contains("does not accept audio input"),
        "{result}"
    );
    assert_eq!(provider.requests.lock().unwrap().len(), before);
    sidecar.end().await;

    std::fs::remove_dir_all(chat(&home, CHAT).join("attachments")).unwrap();
    let mut sidecar = home.start();
    sidecar
        .send(json!({ "type": "run", "prompt": "continue", "sessionId": CHAT }))
        .await;
    let error = sidecar.of("error").await;
    let message = error["message"].as_str().unwrap();
    assert!(
        message.contains("Cannot restore attachment audio.wav"),
        "{error}"
    );
    sidecar.end().await;
}
