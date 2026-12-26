//! Dictation through a provider, as the window asks for it.

use serde_json::{Value, json};

use crate::http::{Answer, Request, Service, json as answer, serve};
use crate::support::{Home, Sidecar};

const RECORDING: &str = "cmVjb3JkZWQtYXVkaW8=";

async fn start(
    reply: impl Fn(&Request) -> Answer + Send + Sync + 'static,
) -> (Service, Home, Sidecar) {
    let service = serve(reply).await;
    let home = Home::with(&service.provider(), |config| {
        config["providers"]["test"]["apiKey"] = "test-voice-secret".into();
        config["providers"]["test"]["headers"] =
            json!({ "X-Speech-Test": "yes", "Content-Type": "application/json" });
        config["voice"] = json!({ "engine": "api", "provider": "test", "model": "whisper-test", "language": "uk" });
    });
    let sidecar = home.start();
    (service, home, sidecar)
}

fn recording(last: u8) -> Value {
    json!({ "type": "voice.transcribe", "id": format!("00000000-0000-4000-8000-00000000000{last}"),
        "mimeType": "audio/webm;codecs=opus", "audio": RECORDING })
}

#[tokio::test]
async fn a_recording_goes_where_the_window_showed_it_would() {
    let (service, _home, mut sidecar) =
        start(|_| answer(&json!({ "text": "Привіт, світ." }))).await;
    let status = sidecar.get(json!({ "type": "voice.status" })).await;
    let place = json!({ "engine": "api", "providerId": "test", "provider": "Test",
        "model": "whisper-test", "language": "uk" });
    assert_eq!(status["voice"], place);
    let silent = json!({ "engine": "off", "voice": "F1", "ready": false });
    assert_eq!(status["speech"], silent);
    let mut config =
        sidecar.get(json!({ "type": "settings.get" })).await["settings"]["config"].clone();
    config["voice"] =
        json!({ "engine": "api", "provider": "test", "model": "changed", "language": "en" });
    let saved = sidecar
        .get(json!({ "type": "settings.save", "config": config }))
        .await;
    assert!(!saved.to_string().contains("test-voice-secret"));
    let mut command = recording(1);
    command["destination"] = place;
    assert_eq!(sidecar.get(command).await["text"], "Привіт, світ.");

    let seen = service.seen();
    let [request] = seen.as_slice() else {
        panic!("one request, not {}", seen.len())
    };
    assert_eq!(request.line, "POST /v1/audio/transcriptions");
    assert_eq!(request.header("authorization"), "Bearer test-voice-secret");
    assert_eq!(request.header("x-speech-test"), "yes");
    let kind = request.header("content-type");
    let edge = kind
        .strip_prefix("multipart/form-data; boundary=")
        .expect("a form");
    let parts: Vec<_> = request.body.split(&format!("--{edge}")).collect();
    let part = |name: &str| {
        let part = parts
            .iter()
            .find(|part| part.contains(&format!("name=\"{name}\"")))
            .expect(name);
        part.trim_matches(['\r', '\n'])
            .split_once("\r\n\r\n")
            .unwrap()
    };
    assert!(part("file").0.contains("filename=\"voice.webm\""));
    for (name, value) in [
        ("file", "recorded-audio"),
        ("model", "whisper-test"),
        ("language", "uk"),
        ("response_format", "json"),
    ] {
        assert_eq!(part(name).1, value, "{name}");
    }
    let chats = sidecar.get(json!({ "type": "sessions.list" })).await;
    assert_eq!(chats["sessions"], json!([]));
    sidecar.end().await;
}

#[tokio::test]
async fn a_wrong_recording_stays_here_and_a_wrong_answer_is_told() {
    let (service, _home, mut sidecar) = start(|_| answer(&json!({ "text": 42 }))).await;
    for (field, value) in [
        ("audio", "%%%"),
        ("mimeType", "text/plain"),
        ("id", "../../secret"),
    ] {
        let mut command = recording(1);
        command[field] = value.into();
        assert_eq!(sidecar.ask(command).await["ok"], false, "{field}");
    }
    assert!(service.seen().is_empty());
    assert_eq!(sidecar.ask(recording(1)).await["ok"], false);
    assert_eq!(service.seen().len(), 1);
    sidecar.end().await;
}

#[tokio::test]
async fn a_cancelled_recording_leaves_room_for_the_next() {
    let calls = std::sync::atomic::AtomicUsize::new(0);
    let (service, _home, mut sidecar) = start(move |_| {
        let first = calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed) == 0;
        if first {
            None
        } else {
            answer(&json!({ "text": "next" }))
        }
    })
    .await;
    let mut command = recording(1);
    command["requestId"] = "first".into();
    sidecar.send(command.clone()).await;
    while service.seen().is_empty() {
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    sidecar
        .send(json!({ "type": "voice.cancel", "id": command["id"] }))
        .await;
    let cancelled = sidecar
        .until(|message| message["requestId"] == "first")
        .await;
    assert_eq!(cancelled["ok"], false);
    assert_eq!(sidecar.get(recording(2)).await["text"], "next");
    sidecar.end().await;
}
