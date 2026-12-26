//! Looks at a chat by an agent that keeps its context.

use std::fs;
use std::sync::{Arc, Mutex};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use fl_base::{Abort, Error, Result};
use fl_events::Message;
use fl_ports::{Twin, TwinFailure};
use fl_proto_services::twin::{TwinDecision, TwinDelegateInput, TwinPhase, TwinVerdict};
use fl_twin_agent::{ProjectTwin, TwinAccess, TwinOptions};
use serde_json::json;

use crate::support::{Fixture, Model, call, decision, first_text, say_text, sent};

fn input(chat: &str) -> TwinDelegateInput {
    TwinDelegateInput {
        phase: TwinPhase::Final,
        user_messages: vec!["Сделай меню".to_owned()],
        task: "Build the menu".to_owned(),
        directive: String::new(),
        result: Some("Меню готово.".to_owned()),
        chat_id: Some(chat.to_owned()),
        since: None,
        areas: None,
    }
}

async fn open(options: TwinOptions) -> ProjectTwin {
    let twin = ProjectTwin::open(options).await;
    twin.configure(json!({ "enabled": true })).await.unwrap();
    twin
}

async fn look(twin: &ProjectTwin, chat: &str) -> Result<TwinDecision> {
    twin.delegate(input(chat), Abort::new()).await
}

fn has_shell() -> bool {
    fl_exec::detect_sandbox().kind != fl_exec::SandboxKind::None
}

#[tokio::test]
async fn finds_the_work_itself_on_the_model_of_the_chat_when_its_own_fails() {
    let f = Fixture::new();
    fs::write(f.cwd.join("menu.css"), "gap: 13px;\n").unwrap();
    f.session("s_watched", "Сделай меню");
    let broken = Model::new("broken", |_| {
        vec![
            crate::support::usage(7, 0),
            Err(Error::invalid("The upstream failed.")),
        ]
    });
    let mut turn = 0;
    let main = Model::new("main", move |request| {
        turn += 1;
        let words = first_text(request);
        let trajectory = words
            .lines()
            .find_map(|line| line.strip_prefix("- Trajectory: "));
        match (turn, has_shell()) {
            (1, true) => call(
                "bash",
                json!({ "command": format!(
                    "grep -o 'built five steps' '{}'; cat menu.css; echo x > menu.css",
                    trajectory.unwrap()
                ) }),
            ),
            (1, false) => call("read", json!({ "path": "menu.css" })),
            _ => decision("Вижу 13px."),
        }
    });
    let mut options = f.options(&broken);
    let target = main.target();
    options.fallback = Arc::new(move || Some(target.clone()));
    let twin = open(options).await;
    let seen = look(&twin, "s_watched").await.unwrap();
    assert_eq!(
        (seen.verdict, seen.model.as_str()),
        (TwinVerdict::Pass, "main")
    );
    assert_eq!(seen.voice, "Вижу 13px.");
    // The failed model was paid too.
    assert_eq!(seen.usage.input, 47.0);
    let requests = main.requests();
    assert!(
        !sent(&requests[0]).contains("13px"),
        "the work itself is not in the message"
    );
    assert!(
        sent(&requests[1]).contains("gap: 13px"),
        "{}",
        sent(&requests[1])
    );
    if has_shell() {
        assert!(sent(&requests[1]).contains("built five steps"));
    }
    assert_eq!(
        fs::read_to_string(f.cwd.join("menu.css")).unwrap(),
        "gap: 13px;\n"
    );
    twin.dispose().await;
}

#[tokio::test]
async fn a_wrong_shape_is_repaired_once() {
    let f = Fixture::new();
    let mut turn = 0;
    let model = Model::new("test", move |_| {
        turn += 1;
        match turn {
            2 => decision("Ok."),
            _ => say_text(r#"{"verdict": "pass"}"#),
        }
    });
    let twin = open(f.options(&model)).await;
    let repaired = look(&twin, "a").await.unwrap();
    assert_eq!(
        (repaired.voice.as_str(), repaired.usage.input),
        ("Ok.", 40.0)
    );
    let users = |request: &fl_events::provider::ModelRequest| {
        let messages = request.messages.iter();
        messages
            .filter(|message| matches!(message, Message::User(_)))
            .count()
    };
    // The question to repair it goes to the same conversation.
    assert_eq!(users(&model.requests()[1]), 2);
    let error = look(&twin, "a").await.unwrap_err();
    assert_eq!(model.count(), 4);
    let failure: &TwinFailure = error.detail().unwrap();
    assert_eq!((failure.usage.input, failure.usage.output), (40.0, 20.0));
    // A context that broke once is not used again.
    assert_eq!(users(&model.requests()[2]), 3);
    let _ = look(&twin, "a").await;
    assert_eq!(users(&model.requests()[4]), 1);
    twin.dispose().await;
}

#[tokio::test]
async fn one_agent_follows_a_chat_until_it_is_released_or_the_limits_change() {
    let f = Fixture::new();
    let model = Model::new("test", |_| decision("Ok."));
    let mut options = f.options(&model);
    let access = Arc::new(Mutex::new(TwinAccess::default()));
    let now = access.clone();
    options.access = Arc::new(move || now.lock().unwrap().clone());
    let twin = open(options).await;
    let size = || model.requests().last().unwrap().messages.len();
    look(&twin, "a").await.unwrap();
    assert_eq!(size(), 1);
    look(&twin, "a").await.unwrap();
    assert_eq!(size(), 3, "it remembers its last look");
    look(&twin, "b").await.unwrap();
    assert_eq!(size(), 1);
    twin.release("a").await.unwrap();
    look(&twin, "a").await.unwrap();
    assert_eq!(size(), 1);
    // The old session would still read what is denied now.
    access.lock().unwrap().denied_paths = vec![f.cwd.join("private")];
    look(&twin, "a").await.unwrap();
    assert_eq!(size(), 1);
    twin.dispose().await;
    assert!(look(&twin, "a").await.is_err());
    assert_eq!(model.count(), 5);
}

#[tokio::test]
async fn looks_at_one_chat_wait_for_each_other() {
    let f = Fixture::new();
    let model = Model::gated(|_| decision("Ok."));
    let twin = open(f.options(&model)).await;
    let first = tokio::spawn(twin.delegate(input("a"), Abort::new()));
    model.reached(1).await;
    let stop = Abort::new();
    let second = tokio::spawn(twin.delegate(input("a"), stop.clone()));
    let third = tokio::spawn(twin.delegate(input("a"), Abort::new()));
    tokio::time::sleep(std::time::Duration::from_millis(30)).await;
    assert_eq!(model.count(), 1);
    stop.abort(Error::cancelled());
    assert!(second.await.unwrap().is_err());
    model.open(2);
    first.await.unwrap().unwrap();
    third.await.unwrap().unwrap();
    assert_eq!(model.count(), 2);
    assert_eq!(model.requests()[1].messages.len(), 3);

    // A stopped look tells what it cost, and its agent goes on.
    let stop = Abort::new();
    let stopped = tokio::spawn(twin.delegate(input("a"), stop.clone()));
    model.reached(3).await;
    tokio::time::sleep(std::time::Duration::from_millis(30)).await;
    stop.abort(Error::invalid("The user went on."));
    let error = stopped.await.unwrap().unwrap_err();
    assert_eq!(error.message, "The user went on.");
    assert_eq!(error.detail::<TwinFailure>().unwrap().usage.input, 20.0);
    model.open(1);
    look(&twin, "a").await.unwrap();
    twin.dispose().await;
}

#[tokio::test]
async fn credentials_never_reach_the_model_or_the_chat() {
    let f = Fixture::new();
    let known = "abcdefghijklmnopqrstu";
    let model = Model::new("test", move |_| decision(&format!("I saw {known}")));
    let mut options = f.options(&model);
    options.secrets = Arc::new(move || vec![known.to_owned()]);
    let twin = open(options).await;
    let code = r#"const path = "C:\\Users\\name"; const unicode = "\\u1234";"#;
    let mut leaking = input("a");
    leaking.user_messages = vec![format!("token=\"{known}\"; keep \\] and \\u1234.")];
    leaking.task = "password=hunter2hunter2hunter2".to_owned();
    leaking.result = Some(code.to_owned());
    let seen = twin.delegate(leaking, Abort::new()).await.unwrap();
    assert!(!seen.voice.contains(known));
    let request = first_text(&model.requests()[0]);
    assert!(request.contains("[redacted"));
    assert!(!request.contains(known) && !request.contains("hunter2hunter2"));
    assert!(request.contains(code), "other text stays as it is");
    twin.dispose().await;
}

#[tokio::test]
async fn names_only_cases_it_knows_and_needs_to_be_on() {
    let f = Fixture::new();
    let answer = Arc::new(Mutex::new(String::new()));
    let id = answer.clone();
    let model = Model::new("test", move |_| {
        let id = id.lock().unwrap().clone();
        crate::support::say(&json!({
            "verdict": "revise", "voice": "", "instructions": "One screen", "emotion": "furious",
            "entryIds": [id, "made-up", id],
        }))
    });
    let twin = open(f.options(&model)).await;
    let rule = json!({ "summary": "s", "content": "One screen", "appliesWhen": "Checkout" });
    let entry = twin.teach(rule).await.unwrap().entries.remove(0).candidate;
    *answer.lock().unwrap() = entry.id.clone();
    let seen = look(&twin, "a").await.unwrap();
    assert_eq!(seen.entry_ids, [entry.id]);
    twin.configure(json!({ "enabled": false })).await.unwrap();
    assert_eq!(
        look(&twin, "a").await.unwrap_err().message,
        "Twin is disabled"
    );
    twin.dispose().await;
}

#[tokio::test]
async fn a_screenshot_is_seen_only_by_a_model_with_vision() {
    const PIXELS: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+/l9sAAAAASUVORK5CYII=";
    for (modalities, images) in [(vec!["text", "image"], 1), (vec!["text"], 0)] {
        let f = Fixture::new();
        fs::write(f.cwd.join("page.png"), STANDARD.decode(PIXELS).unwrap()).unwrap();
        let mut turn = 0;
        let model = Model::new("test", move |_| {
            turn += 1;
            match turn {
                1 => call("read", json!({ "path": "page.png" })),
                _ => decision("Ok."),
            }
        });
        let mut target = model.target();
        let modalities = modalities.iter().map(|name| (*name).to_owned()).collect();
        target.model.modalities = Some(Arc::new(modalities));
        let mut options = f.options(&model);
        options.target = Arc::new(move |_| Ok(target.clone()));
        let twin = open(options).await;
        look(&twin, "a").await.unwrap();
        let request = &model.requests()[1];
        let shown: usize = request
            .messages
            .iter()
            .map(|message| match message {
                Message::User(message) => message.images.as_ref().map_or(0, Vec::len),
                _ => 0,
            })
            .sum();
        assert_eq!(shown, images);
        twin.dispose().await;
    }
}
