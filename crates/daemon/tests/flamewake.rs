use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Json;
use axum::extract::State;
use axum::routing::post;

use fl_base::json::JsonObject;
use fl_base::testing::temp_dir;
use fl_config::{CONFIG_FILE, SecretBackend, load_secrets, set_secret_backend};
use fl_daemon::{Daemon, DaemonOptions, start_daemon};
use fl_daemon_core::{DaemonClient, Log};
use serde_json::{Value, json};

/// An engine that answers what it is told and writes it down.
const ENGINE: &str = r#"#!/bin/sh
while IFS= read -r line; do
  echo "$line" >> "$FLAMEWAKE_MEMORY/asks"
  case "$line" in
    *'"type":"ready"'*)
      echo '{"type":"hello","system":"linux","version":"1","mics":[],"needs":[],"settings":{"key":false,"model":null,"lang":"en","usd_per_hour":1,"private":[],"terms":[],"talk_key":"Space","mic":null,"calm":false,"met":true}}'
      echo '{"type":"state","state":"listening","text":""}' ;;
    *'"text":"think"'*)
      echo '{"type":"think","id":"t","provider":"test","model":"seer","messages":[{"role":"system","content":"Rules"},{"role":"user","content":[{"type":"text","text":"past"},{"type":"image_url","image_url":{"url":"data:image/jpeg;base64,AAAA"}},{"type":"text","text":"now"}]}],"tools":[{"function":{"name":"hand","description":"Use a hand.","parameters":{"type":"object","properties":{}}}}],"effort":"low","max_tokens":100}' ;;
    *'"type":"set"'*)
      value=${line#*'"value":"'}; value=${value%%'"'*}
      echo "the key is $value" >&2
      echo "{\"type\":\"state\",\"state\":\"needs\",\"text\":\"$value\"}"
      case "$value" in
        *-bad) echo '{"type":"check","what":"key","ok":false,"text":"Refused.","progress":1}' ;;
        *-good) echo '{"type":"check","what":"key","ok":true,"text":"Ready.","progress":1}' ;;
      esac ;;
    *'"type":"stop"'*) exit 1 ;;
    *'"type":"say"'*)
      echo '{"type":"said","id":1,"text":"Hello","kind":"typed","at":1}'
      echo '{"type":"answer","said":1,"text":"Received."}' ;;
    *'"type":"task"'*)
      id=${line#*'"id":"'}; id=${id%%'"'*}
      echo "{\"type\":\"finished\",\"task\":\"$id\",\"ok\":true,\"text\":\"done\"}" ;;
    *'"type":"quit"'*) exit 0 ;;
  esac
done
"#;

fn object(value: Value) -> JsonObject {
    match value {
        Value::Object(fields) => fields,
        _ => JsonObject::new(),
    }
}

/// Asks until `ready` accepts the answer.
async fn until(
    client: &DaemonClient,
    id: &str,
    command: Value,
    ready: impl Fn(&JsonObject) -> bool,
) -> JsonObject {
    let mut last = JsonObject::new();
    for _ in 0..200 {
        let reply = client.send(id, object(command.clone())).await;
        last = reply.expect("answers");
        if ready(&last) {
            return last;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("never ready: {last:?}");
}

fn kinds(reply: &JsonObject) -> Vec<&str> {
    let history = reply.get("history").and_then(Value::as_array);
    let history = history.into_iter().flatten();
    history.filter_map(|tell| tell["type"].as_str()).collect()
}

/// A daemon of `folder/profile` whose Flamewake is the scripted engine.
async fn start(folder: &Path, log: Log) -> (Arc<Daemon>, DaemonClient, String) {
    let engine = folder.join("engine");
    std::fs::write(&engine, ENGINE).expect("writes");
    std::fs::set_permissions(&engine, std::fs::Permissions::from_mode(0o755)).expect("mode");
    let mut options = DaemonOptions::new(folder.join("profile"));
    options
        .env
        .insert("FLECTEN_FLAMEWAKE".into(), engine.into_os_string());
    options.log = log;
    // A runtime that ends at once: the tests need none.
    fl_daemon::set_runtime_program("false".into());
    let daemon = start_daemon(options).await.expect("starts");
    let client = DaemonClient::new(&daemon.record.url, &daemon.record.token);
    let id = client
        .open(&folder.to_string_lossy(), false)
        .await
        .expect("opens")
        .id;
    (daemon, client, id)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_engine_answers_and_takes_tasks_without_a_runtime() {
    let folder = temp_dir();
    let folder: &Path = folder.as_ref();
    let (daemon, client, id) = start(folder, Arc::new(|_| {})).await;

    let state = json!({ "type": "flamewake.state" });
    let off = client
        .send(&id, object(state.clone()))
        .await
        .expect("answers");
    assert_eq!(off["status"], "off");
    assert_eq!(kinds(&off), ["models"]);

    let wrong = client
        .send(&id, object(json!({ "type": "flamewake.enable" })))
        .await;
    assert_eq!(wrong.expect("answers")["error"], "Choose on or off.");
    let enable = json!({ "type": "flamewake.enable", "on": true });
    client.send(&id, object(enable)).await.expect("answers");
    until(&client, &id, state.clone(), |reply| reply["status"] == "on").await;

    let say = json!({ "type": "flamewake.ask", "ask": { "type": "say", "text": "Hello" } });
    let said = client.send(&id, object(say)).await.expect("answers");
    assert_eq!(said["ok"], true);
    let reply = until(&client, &id, state, |reply| {
        kinds(reply).contains(&"answer")
    })
    .await;
    assert_eq!(
        kinds(&reply),
        ["models", "hello", "state", "said", "answer"]
    );

    let task = json!({ "lineId": "l", "from": "Line", "text": "Open the page" });
    let made = client.call("POST", "/v1/flamewake/tasks", Some(task)).await;
    assert!(made.expect("taken")["id"].is_string());
    let empty = json!({ "lineId": "l", "from": "Line", "text": "" });
    let refused = client
        .call("POST", "/v1/flamewake/tasks", Some(empty))
        .await;
    assert_eq!(
        refused.expect_err("refused").message,
        "Invalid desktop task."
    );
    for _ in 0..200 {
        let now = client
            .call("GET", "/v1/flamewake", None)
            .await
            .expect("answers");
        if now["tasks"] == json!([]) {
            daemon.stop().await;
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("the task never ended");
}

type Asked = Arc<Mutex<Vec<Value>>>;

/// A model that says "Hi" and uses a tool, in pieces.
async fn model(
    State(asked): State<Asked>,
    Json(body): Json<Value>,
) -> impl axum::response::IntoResponse {
    asked.lock().expect("asked").push(body);
    let call = |call: Value| json!({ "choices": [{ "delta": { "tool_calls": [call] } }] });
    let chunks = [
        json!({ "choices": [{ "delta": { "content": "Hi" } }] }),
        call(
            json!({ "index": 2, "id": "call_1", "type": "function", "function": { "name": "hand", "arguments": "{" } }),
        ),
        call(json!({ "index": 2, "function": { "arguments": "}" } })),
        json!({ "choices": [{ "delta": {}, "finish_reason": "tool_calls" }] }),
        json!({ "choices": [], "usage": { "prompt_tokens": 12, "completion_tokens": 4 } }),
    ];
    let lines: String = chunks
        .iter()
        .map(|chunk| format!("data: {chunk}\n\n"))
        .collect();
    (
        [("content-type", "text/event-stream")],
        lines + "data: [DONE]\n\n",
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn the_engine_thinks_with_the_models_of_the_profile_and_keeps_its_key_secret() {
    set_secret_backend(Some(SecretBackend::File));
    let folder = temp_dir();
    let folder: &Path = folder.as_ref();
    let profile = folder.join("profile");
    let asked = Asked::default();
    let models = axum::Router::new().route("/v1/chat/completions", post(model));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("binds");
    let address = listener.local_addr().expect("an address");
    let serving = axum::serve(listener, models.with_state(Arc::clone(&asked)));
    let serving = tokio::spawn(async move { serving.await });
    std::fs::create_dir(&profile).expect("a folder");
    let provider = json!({
        "protocol": "openai-chat", "baseUrl": format!("http://{address}/v1"), "apiKey": "test-key",
        "models": { "seer": { "vision": true, "tools": true }, "blind": { "vision": false } }
    });
    let config = json!({
        "useDefaults": false, "provider": "test", "model": "seer", "providers": { "test": provider }
    });
    std::fs::write(profile.join(CONFIG_FILE), config.to_string()).expect("writes");
    let logs: Arc<Mutex<Vec<String>>> = Arc::default();
    let logged = Arc::clone(&logs);
    let log: Log = Arc::new(move |line| logged.lock().expect("logs").push(line.to_owned()));
    let (daemon, client, id) = start(folder, log).await;

    let state = json!({ "type": "flamewake.state" });
    let off = client
        .send(&id, object(state.clone()))
        .await
        .expect("answers");
    let items = off["history"][0]["items"].as_array().expect("models");
    assert_eq!(items.len(), 1, "{items:?}");
    assert_eq!(
        (&items[0]["provider"], &items[0]["model"]),
        (&json!("test"), &json!("seer"))
    );
    let ask = async |ask: Value| {
        let ask = object(json!({ "type": "flamewake.ask", "ask": ask }));
        assert_eq!(client.send(&id, ask).await.expect("answers")["ok"], true);
    };
    let enable = json!({ "type": "flamewake.enable", "on": true });
    client.send(&id, object(enable)).await.expect("answers");
    until(&client, &id, state.clone(), |reply| {
        kinds(reply).contains(&"hello")
    })
    .await;

    ask(json!({ "type": "say", "text": "think" })).await;
    let notes = profile.join("atlas/flamewake/asks");
    let told = || -> Vec<Value> {
        let text = std::fs::read_to_string(&notes).unwrap_or_default();
        let asks = text
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok());
        let asks = asks.filter(|ask| {
            ask["type"]
                .as_str()
                .is_some_and(|kind| kind.starts_with("thought"))
        });
        asks.collect()
    };
    for _ in 0..400 {
        if told()
            .last()
            .is_some_and(|ask| ask["type"] == "thought_end")
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let mut thoughts = told();
    let end = thoughts.pop().expect("an end");
    let usage = (&end["error"], &end["refused"], &end["prompt_tokens"]);
    assert_eq!(usage, (&Value::Null, &json!(false), &json!(12)), "{end}");
    assert_eq!(thoughts[0]["text"], "Hi");
    let calls = || thoughts.iter().filter_map(|ask| ask.get("call"));
    assert!(calls().all(|call| call["index"] == 0), "{thoughts:?}");
    assert_eq!(
        calls()
            .filter_map(|call| call["name"].as_str())
            .collect::<String>(),
        "hand"
    );
    assert_eq!(
        calls()
            .filter_map(|call| call["args"].as_str())
            .collect::<String>(),
        "{}"
    );
    let sent = asked.lock().expect("asked").remove(0);
    let image =
        json!({ "type": "image_url", "image_url": { "url": "data:image/jpeg;base64,AAAA" } });
    assert_eq!(
        sent["messages"][0],
        json!({ "role": "system", "content": "Rules" })
    );
    assert_eq!(
        sent["messages"][1]["content"][0],
        json!({ "type": "text", "text": "past" })
    );
    assert_eq!(sent["messages"][1]["content"][1], image);
    assert_eq!(
        sent["messages"][2],
        json!({ "role": "user", "content": "now" })
    );

    let key = "fw-only-for-this-test";
    ask(json!({ "type": "set", "name": "key", "value": key })).await;
    let needs = until(&client, &id, state.clone(), |reply| {
        reply["history"].to_string().contains("[redacted]")
    })
    .await;
    let name = "FIREWORKS_API_KEY";
    let saved = load_secrets(&profile, vec![name.to_owned()]).await;
    assert_eq!(saved.get(name).map(String::as_str), Some(key));
    for _ in 0..200 {
        if logs
            .lock()
            .expect("logs")
            .iter()
            .any(|line| line.contains("the key is"))
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let logs = logs.lock().expect("logs").join("\n");
    assert!(
        logs.contains("[flamewake]") && logs.contains("the key is"),
        "{logs}"
    );
    assert!(!logs.contains(key) && !json!(needs).to_string().contains(key));

    // With a key saved, another one replaces it only after the engine has seen it work.
    ask(json!({ "type": "set", "name": "key", "value": "fw-second-bad" })).await;
    ask(json!({ "type": "say", "text": "Hello" })).await;
    until(&client, &id, state.clone(), |reply| {
        kinds(reply).contains(&"answer")
    })
    .await;
    let saved = load_secrets(&profile, vec![name.to_owned()]).await;
    assert_eq!(saved.get(name).map(String::as_str), Some(key));
    ask(json!({ "type": "set", "name": "key", "value": "fw-third-good" })).await;
    let mut now = None;
    for _ in 0..200 {
        let saved = load_secrets(&profile, vec![name.to_owned()]).await;
        now = saved.get(name).cloned();
        if now.as_deref() == Some("fw-third-good") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(now.as_deref(), Some("fw-third-good"));

    // The engine ends without being asked: a new one starts.
    ask(json!({ "type": "stop" })).await;
    let starts = || {
        std::fs::read_to_string(&notes)
            .unwrap_or_default()
            .matches(r#""type":"ready""#)
            .count()
    };
    for _ in 0..400 {
        if starts() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(starts(), 2);
    until(&client, &id, state, |reply| reply["status"] == "on").await;
    daemon.stop().await;
    serving.abort();
}
