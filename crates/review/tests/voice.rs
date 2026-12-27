use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use fl_base::{Abort, BoxFuture, Result};
use fl_config::{HarnessConfig, default_config};
use fl_ports::{SpeechBackend, SpeechFile, SpeechRequest, SpeechSynthesis};
use fl_review::VoiceService;
use serde_json::{Value, json};

const ID: &str = "00000000-0000-4000-8000-000000000000";

#[derive(Default)]
struct Backend {
    sent: Mutex<Vec<SpeechRequest>>,
    spoken: Mutex<Vec<SpeechSynthesis>>,
}

/// Two channels of one sample each: 2 and 4.
fn stereo_wav() -> Vec<u8> {
    let mut wav = b"RIFF\x28\0\0\0WAVEfmt \x10\0\0\0\x01\0\x02\0".to_vec();
    wav.extend(8000u32.to_le_bytes());
    wav.extend(32000u32.to_le_bytes());
    wav.extend(b"\x04\0\x10\0data\x04\0\0\0\x02\0\x04\0");
    wav
}

impl SpeechBackend for Backend {
    fn api_key(&self, _: &str) -> Result<Option<String>> {
        Ok(Some("key".to_owned()))
    }
    fn post<'a>(&'a self, request: SpeechRequest, _: &'a Abort) -> BoxFuture<'a, Result<String>> {
        self.sent.lock().unwrap().push(request);
        Box::pin(async { Ok(r#"{"text":"hello"}"#.to_owned()) })
    }
    fn synthesize<'a>(
        &'a self,
        request: SpeechSynthesis,
        _: usize,
        _: &'a Abort,
    ) -> BoxFuture<'a, Result<Vec<u8>>> {
        self.spoken.lock().unwrap().push(request);
        Box::pin(async { Ok(stereo_wav()) })
    }
    fn chatgpt<'a>(&'a self, _: SpeechFile, _: &'a Abort) -> BoxFuture<'a, Result<(u16, String)>> {
        Box::pin(async { Ok((500, String::new())) })
    }
    fn kill_tree(&self, _: u32) {}
}

fn config(voice: Value) -> Arc<HarnessConfig> {
    let mut config = default_config();
    config.provider = config
        .providers
        .iter()
        .find(|(_, p)| p.protocol.as_str() == "openai-chat" && p.sign_in.is_none())
        .map(|(name, _)| name.clone())
        .unwrap();
    config.voice = Some(serde_json::from_value(voice).unwrap());
    Arc::new(config)
}

fn service(
    voice: Value,
    home: &Path,
    helper: Option<Vec<OsString>>,
) -> (VoiceService, Arc<Backend>) {
    let config = config(voice);
    let backend = Arc::new(Backend::default());
    let source = Arc::new(move || config.clone());
    let service = VoiceService::with_runtime(source, backend.clone(), home.to_owned(), helper);
    (service, backend)
}

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("fl-voice-{name}-{}", fl_base::hash::uuid()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn recording(mime: &str, audio: &str) -> Value {
    json!({ "type": "voice.transcribe", "id": ID, "audio": audio, "mimeType": mime })
}

#[tokio::test]
async fn a_provider_recognizes_and_speaks() {
    let home = temp("api");
    let (service, backend) = service(json!({ "speech": { "engine": "api" } }), &home, None);
    let audio = "audio/ogg;codecs=opus";
    assert_eq!(
        service.transcribe(recording(audio, "AAAA")).await.unwrap(),
        "hello"
    );
    {
        let sent = backend.sent.lock().unwrap();
        assert!(
            sent[0].url.ends_with("/audio/transcriptions"),
            "{}",
            sent[0].url
        );
        assert_eq!(sent[0].file.name, "voice.ogg");
        let key = ("Authorization".to_owned(), "Bearer key".to_owned());
        assert!(sent[0].headers.contains(&key));
    }
    let corrupt = service
        .transcribe(recording(audio, "AAB="))
        .await
        .unwrap_err();
    assert!(corrupt.message.contains("corrupted"), "{}", corrupt.message);
    assert!(service.transcribe(recording(audio, "!!!!")).await.is_err());
    let status = service.status().await.unwrap();
    assert_eq!(status["model"], "whisper-1");
    assert_eq!(status.get("live"), None);
    assert_eq!(
        service.speech_status().await,
        json!({ "engine": "api", "voice": "F1", "ready": true })
    );
    let spoken = service
        .speak(json!({ "id": ID, "text": "Hi.", "language": "en-GB" }))
        .await
        .unwrap();
    assert_eq!(spoken["sampleRate"], 8000);
    // Mono: one sample, the mean of 2 and 4.
    let audio = STANDARD.decode(spoken["audio"].as_str().unwrap()).unwrap();
    assert_eq!((audio.len(), &audio[44..]), (46, &[3, 0][..]));
    std::fs::remove_dir_all(&home).unwrap();
    let sent = backend.spoken.lock().unwrap();
    assert!(sent[0].url.ends_with("/audio/speech"), "{}", sent[0].url);
    assert!(
        sent[0]
            .body
            .starts_with(r#"{"model":"tts-1","voice":"F1","input":"Hi.""#),
        "{}",
        sent[0].body
    );
}

/// Stands in for `flecten-js --voice-host`; logs what it was given.
const HOST: &str = r#"
import json, os, sys, time
log, args = sys.argv[1], sys.argv[2:]
if len(args) == 1:
    device = {"name": "Fixture GPU", "kind": "vulkan", "memory": 8500000000, "type": 1}
    print(json.dumps({"devices": [device], "memory": 16000000000, "cpu": "cpu"}))
    sys.exit()
answers = 0
while True:
    head = sys.stdin.buffer.read(4)
    if len(head) < 4: break
    audio = sys.stdin.buffer.read(int.from_bytes(head, "little"))
    answers += 1
    backends = os.environ.get("TRANSCRIBE_BACKENDS", "")
    with open(log + ".tmp", "w") as out:
        json.dump({"pid": os.getpid(), "args": args[1:], "audio": list(audio), "answers": answers, "backends": backends}, out)
    os.replace(log + ".tmp", log)
    if audio[0] == 0: time.sleep(30)
    if audio[0] == 7 and not backends: time.sleep(30)
    if audio[0] == 9 and not backends: sys.exit(1)
    print("driver noise")
    print(json.dumps({"text": "Локальная диктовка."}), flush=True)
"#;

fn alive(pid: &Value) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn the_local_engine_names_what_is_missing_keeps_one_model_and_cancels() {
    let home = temp("local");
    let script = home.join("host.py");
    let log = home.join("started.json");
    std::fs::write(&script, HOST).unwrap();
    let helper: Vec<OsString> = vec!["python3".into(), script.into(), log.clone().into()];
    let voice = |local: Value| json!({ "engine": "local", "language": "ru", "local": local });
    let (unchosen, _) = service(voice(json!({})), &home, Some(helper.clone()));
    let error = unchosen.status().await.unwrap_err();
    assert!(
        error.message.starts_with("Choose a speech model"),
        "{}",
        error.message
    );
    let (service, backend) = service(
        voice(json!({ "model": "parakeet-ultra" })),
        &home,
        Some(helper),
    );
    let error = service.status().await.unwrap_err();
    assert!(
        error.message.contains("not downloaded"),
        "{}",
        error.message
    );
    let check = json!({ "id": ID, "language": "ru" });
    let missing = service.setup(check.clone(), false).await.unwrap();
    assert_eq!(missing["engine"], false);
    assert_eq!(missing["languages"], json!(["ru"]));
    assert_eq!(missing.get("device"), None);

    let engine = home.join("runtimes/transcribe-0.6.0");
    std::fs::create_dir_all(&engine).unwrap();
    std::fs::write(engine.join("libtranscribe.so"), "fixture").unwrap();
    let models = home.join("models/transcribe");
    std::fs::create_dir_all(&models).unwrap();
    let model = models.join("parakeet-ultra-Q8_0.gguf");
    // A sparse file of the pinned size takes no disk space.
    std::fs::File::create(&model)
        .unwrap()
        .set_len(740_363_168)
        .unwrap();

    let ready = service.setup(check.clone(), false).await.unwrap();
    assert_eq!(
        (&ready["engine"], &ready["device"]),
        (&json!(true), &json!("Fixture GPU"))
    );
    assert_eq!(ready["recommended"], "parakeet-ultra");
    let row = &ready["models"][0];
    assert_eq!(
        (
            &row["installed"],
            &row["missing"],
            &row["speed"],
            &row["error"]
        ),
        (&json!(true), &json!([]), &json!("fast"), &json!(5.6))
    );
    let unknown = json!({ "id": ID, "language": "ru", "model": "other" });
    let error = service.setup(unknown, true).await.unwrap_err();
    assert!(error.message.contains("Unknown"), "{}", error.message);

    let destination = service.status().await.unwrap();
    assert_eq!(
        destination,
        json!({ "engine": "local", "providerId": "local", "provider": "NVIDIA Parakeet Ultra",
            "model": "parakeet-ultra", "language": "ru", "live": true })
    );
    let webm = service
        .transcribe(recording("audio/webm", "AQID"))
        .await
        .unwrap_err();
    assert!(webm.message.contains("WAV"), "{}", webm.message);
    let started = || -> Value { serde_json::from_slice(&std::fs::read(&log).unwrap()).unwrap() };
    let mut input = recording("audio/wav", "AQID");
    input["destination"] = destination;
    assert_eq!(
        service.transcribe(input).await.unwrap(),
        "Локальная диктовка."
    );
    assert_eq!(started()["audio"], json!([1, 2, 3]));
    assert_eq!(started()["args"], json!([model.to_str().unwrap(), "ru"]));

    // The words while talking and the final ones come from one loaded model.
    let mut live = recording("audio/wav", "BA==");
    live["live"] = json!(true);
    service.transcribe(live).await.unwrap();
    let talking = started()["pid"].clone();
    service
        .transcribe(recording("audio/wav", "BAU="))
        .await
        .unwrap();
    assert_eq!(
        (&started()["pid"], &started()["answers"]),
        (&talking, &json!(2))
    );
    assert!(!alive(&talking));
    // A card without free memory fails; the processor does not.
    service
        .transcribe(recording("audio/wav", "CQ=="))
        .await
        .unwrap();
    assert_eq!(started()["backends"], "cpu");
    // Neither does a card whose driver hangs, long before the whole recording's limit.
    std::fs::remove_file(&log).unwrap();
    let running = service.clone();
    let hung =
        tokio::spawn(async move { running.transcribe(recording("audio/wav", "Bw==")).await });
    while !log.exists() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(90)).await;
    tokio::time::resume();
    hung.await.unwrap().unwrap();
    assert_eq!(started()["backends"], "cpu");

    std::fs::remove_file(&log).unwrap();
    let running = service.clone();
    let slow =
        tokio::spawn(async move { running.transcribe(recording("audio/wav", "AAAA")).await });
    while !log.exists() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let pid = started()["pid"].clone();
    service.cancel(ID);
    assert!(slow.await.unwrap().is_err());
    assert!(!alive(&pid));
    service
        .transcribe(recording("audio/wav", "AQ=="))
        .await
        .unwrap();
    assert!(
        backend.sent.lock().unwrap().is_empty(),
        "audio stays on this computer"
    );
    service.dispose();
    std::fs::remove_dir_all(home).unwrap();
}

/// Stands in for the Python that runs `speech-worker.py`.
const WORKER: &str = r#"#!/usr/bin/env python3
import json, os, sys, time
args = sys.argv[1:]
home = args[args.index("--home") + 1]
wav = bytes.fromhex("524946462600000057415645666d7420100000000100010044ac0000885801000200100064617461020000000000")
if "check" in args:
    print(json.dumps({"ready": True, "message": "Fixture model ready"}))
    sys.exit()
for line in iter(sys.stdin.readline, ""):
    request = json.loads(line)
    if request["type"] == "warm":
        print(json.dumps({"ready": True}), flush=True)
        continue
    with open(home + "/spoke.tmp", "w") as out:
        json.dump({"pid": os.getpid(), "request": request}, out)
    os.replace(home + "/spoke.tmp", home + "/spoke.json")
    if request["text"] == "wait": time.sleep(30)
    sys.stdout.buffer.write((json.dumps({"bytes": len(wav)}) + "\n").encode() + wav)
    sys.stdout.buffer.flush()
"#;

#[cfg(target_os = "linux")]
#[tokio::test]
async fn spoken_answers_come_from_one_warm_process_and_a_canceled_one_is_replaced() {
    use std::os::unix::fs::PermissionsExt;
    let home = temp("speech");
    let (off, _) = service(json!({}), &home, None);
    let error = off
        .speak(json!({ "id": ID, "text": "Hi.", "language": "en" }))
        .await;
    assert!(error.unwrap_err().message.contains("off"));
    let (service, _) = service(json!({ "speech": { "engine": "supertonic" } }), &home, None);
    assert_eq!(service.speech_status().await["ready"], false);
    let python = home.join("runtimes/supertonic/bin/python");
    std::fs::create_dir_all(python.parent().unwrap()).unwrap();
    std::fs::write(&python, WORKER).unwrap();
    std::fs::set_permissions(&python, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(
        service.speech_status().await["message"],
        "Fixture model ready"
    );

    let spoke = || -> Value {
        serde_json::from_slice(&std::fs::read(home.join("spoke.json")).unwrap()).unwrap()
    };
    let say = |text: &str| json!({ "id": ID, "text": text, "language": "en-GB" });
    service.warm();
    assert_eq!(
        service.speak(say("Hello.")).await.unwrap()["sampleRate"],
        44_100
    );
    let first = spoke();
    assert_eq!(
        first["request"],
        json!({ "type": "speak", "text": "Hello.", "language": "en", "voice": "F1",
            "speed": 1.05, "maxBytes": 3_144_704 })
    );
    service.speak(say("Again.")).await.unwrap();
    assert_eq!(spoke()["pid"], first["pid"]);
    let running = service.clone();
    let slow = say("wait");
    let slow = tokio::spawn(async move { running.speak(slow).await });
    while spoke()["request"]["text"] != "wait" {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    service.cancel(ID);
    assert!(slow.await.unwrap().is_err());
    assert!(!alive(&first["pid"]));
    service.speak(say("Hello.")).await.unwrap();
    assert_ne!(spoke()["pid"], first["pid"]);
    service.dispose();
    std::fs::remove_dir_all(home).unwrap();
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn preparing_supertonic_downloads_the_model_only_when_it_is_missing() {
    use std::os::unix::fs::PermissionsExt;
    const LOADER: &str = r#"
NAMES = ["onnx/tts.json", "onnx/unicode_indexer.json", "voice_styles/F1.json"]

def has_all_onnx_modules(model):
    return (model / "onnx").is_dir()

def download_model(model, model_name=None):
    for name in NAMES:
        (model / name).parent.mkdir(parents=True, exist_ok=True)
        (model / name).touch()
    with open(__file__ + ".calls", "a") as calls:
        calls.write(model_name)
"#;
    let home = temp("prepare");
    let module = home.join("supertonic");
    std::fs::create_dir_all(&module).unwrap();
    std::fs::write(module.join("__init__.py"), "").unwrap();
    std::fs::write(module.join("loader.py"), LOADER).unwrap();
    // The environment is there already: pip says nothing, the worker runs in a plain Python.
    let python = home.join("runtimes/supertonic/bin/python");
    std::fs::create_dir_all(python.parent().unwrap()).unwrap();
    let script = format!(
        "#!/bin/sh\n[ \"$1\" = -m ] && exit 0\nPYTHONPATH='{}' exec python3 \"$@\"\n",
        home.display()
    );
    std::fs::write(&python, script).unwrap();
    std::fs::set_permissions(&python, std::fs::Permissions::from_mode(0o755)).unwrap();
    let (service, _) = service(json!({ "speech": { "engine": "supertonic" } }), &home, None);
    let first = service.prepare_speech(json!({ "id": ID })).await.unwrap();
    assert_eq!(first["ready"], true, "{first}");
    assert_eq!(
        service.prepare_speech(json!({ "id": ID })).await.unwrap(),
        first
    );
    let calls = std::fs::read_to_string(module.join("loader.py.calls")).unwrap();
    assert_eq!(calls, "supertonic-3");
    std::fs::remove_dir_all(home).unwrap();
}
