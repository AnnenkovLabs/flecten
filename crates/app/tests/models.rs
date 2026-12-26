use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Value, json};

use crate::provider::{Provider, Turn, answer, serve};
use crate::support::{CHAT, Home, Sidecar};

const OTHER: &str = "s_other";

fn has(value: &Value, parts: Value) {
    for (key, wanted) in parts.as_object().unwrap() {
        assert_eq!(&value[key], wanted, "{key}: {value}");
    }
}

/// A second service at the same address whose models have levels and a variant.
fn roles(provider: &Provider, models: &[&str]) -> Value {
    let model = |id: &&str| {
        let model = json!({
            "context": 32_000, "output": 2048, "vision": false, "reasoning": true,
            "reasoningMode": "effort", "reasoningLevels": ["low", "high"],
            "variants": { "careful": { "body": { "marker": "careful" }, "maxOutputTokens": 512 } }
        });
        ((*id).to_owned(), model)
    };
    let models: serde_json::Map<String, Value> = models.iter().map(model).collect();
    let address = provider.url.replace("/v1", "/roles/v1");
    json!({ "protocol": "openai-chat", "baseUrl": address, "models": models })
}

async fn choose(sidecar: &mut Sidecar, choice: Value) -> Value {
    let mut command = choice;
    command["type"] = "model.set".into();
    sidecar.get(command).await["info"].clone()
}

async fn info(sidecar: &mut Sidecar, chat: &str) -> Value {
    let status = json!({ "type": "status", "sessionId": chat });
    sidecar.get(status).await["info"].clone()
}

#[tokio::test]
async fn a_model_chosen_for_one_chat_stays_with_it() {
    let provider = serve(Vec::new()).await;
    let home = Home::with(&provider, |config| {
        config["providers"]["roles"] = roles(&provider, &["deep"]);
        config["providers"]["test"]["models"]["small"] =
            json!({ "context": 64_000, "output": 2048, "reasoning": false });
    });
    let mut sidecar = home.start();
    sidecar.run(CHAT, "Hi").await;
    sidecar.run(OTHER, "Hi").await;
    let deep =
        json!({ "provider": "roles", "model": "deep", "reasoning": "high", "variant": "careful" });
    let mut choice = deep.clone();
    choice["sessionId"] = CHAT.into();
    let chosen = choose(&mut sidecar, choice).await;
    has(&chosen, deep.clone());
    has(
        &chosen,
        json!({ "sessionId": CHAT, "contextWindow": 32_000 }),
    );
    let deep_run = json!({ "model": "deep", "reasoning_effort": "high", "marker": "careful", "max_tokens": 512 });
    sidecar.run(CHAT, "Again").await;
    has(&provider.last(), deep_run.clone());
    assert_eq!(provider.of("deep")[0].0, "/roles/v1/chat/completions");
    sidecar.run(OTHER, "Again").await;
    assert_eq!(provider.last()["model"], "m");

    // The default of the project is for new chats only.
    let default = choose(
        &mut sidecar,
        json!({ "provider": "test", "model": "small" }),
    )
    .await;
    has(&default, json!({ "model": "small" }));
    assert!(default.get("sessionId").is_none(), "{default}");
    has(&info(&mut sidecar, CHAT).await, deep.clone());
    for (chat, model) in [(OTHER, "m"), ("s_new", "small")] {
        sidecar.run(chat, "Next").await;
        assert_eq!(provider.last()["model"], model, "{chat}");
    }
    sidecar.end().await;
    let mut sidecar = home.start();
    has(&info(&mut sidecar, CHAT).await, deep);
    sidecar.run(CHAT, "After the restart").await;
    has(&provider.last(), deep_run);
    sidecar.end().await;
}

#[tokio::test]
async fn a_choice_counts_before_the_first_run_and_the_last_one_wins() {
    let provider = serve(Vec::new()).await;
    let home = Home::with(&provider, |config| {
        config["providers"]["roles"] = roles(&provider, &["deep"]);
    });
    let mut sidecar = home.start();
    let set = |model: Value| {
        let mut command = json!({ "type": "model.set", "sessionId": "s_draft" });
        command
            .as_object_mut()
            .unwrap()
            .extend(model.as_object().unwrap().clone());
        command
    };
    sidecar
        .send(set(json!({ "provider": "test", "model": "m" })))
        .await;
    sidecar
        .send(set(
            json!({ "provider": "roles", "model": "deep", "reasoning": "low" }),
        ))
        .await;
    assert_eq!(sidecar.of("model.selected").await["model"], "m");
    assert_eq!(sidecar.of("model.selected").await["model"], "deep");
    for (chat, model, reason) in [
        ("../escape", "m", "sessionId is invalid"),
        ("s_draft", "missing", "unknown model"),
    ] {
        let refused = sidecar
            .ask(json!({ "type": "model.set", "sessionId": chat, "provider": "test", "model": model }))
            .await;
        let error = refused["error"].as_str().unwrap_or_default();
        assert!(
            error.to_lowercase().contains(&reason.to_lowercase()),
            "{refused}"
        );
    }
    sidecar.end().await;
    let mut sidecar = home.start();
    sidecar.run("s_draft", "Hi").await;
    has(
        &provider.last(),
        json!({ "model": "deep", "reasoning_effort": "low" }),
    );
    sidecar.end().await;
}

/// A service whose next answer hands work over when `delegate` is set.
async fn delegating(name: &'static str, args: Value) -> (Provider, Arc<AtomicBool>) {
    let delegate = Arc::new(AtomicBool::new(false));
    let hand_over = delegate.clone();
    let provider = answer(move |request| {
        let is_chat = request["model"] == "m" || request["model"] == "talker";
        if is_chat && hand_over.swap(false, Ordering::SeqCst) {
            return Turn::Tool(name, args.clone());
        }
        Turn::Text(match request["model"].as_str() {
            Some("talker") => "Working on the request.",
            Some("m" | "worker" | "alternate") => "<summary>Completed.</summary>",
            _ => r#"{"summary":"Sources checked."}"#,
        })
    })
    .await;
    (provider, delegate)
}

async fn worked(sidecar: &mut Sidecar) {
    let ended = |m: &Value| m["type"] == "worker.event" && m["event"]["type"] == "session.finished";
    sidecar.until(ended).await;
}

#[tokio::test]
async fn talker_and_worker_have_models_of_their_own_until_the_chat_works_alone() {
    let task = json!({ "operation": "start", "task": "Investigate the sources and report." });
    let (provider, delegate) = delegating("worker", task).await;
    let home = Home::with(&provider, |config| {
        config["reasoning"] = "medium".into();
        config["providers"]["test"]["models"]["m"]["reasoning"] = true.into();
        config["providers"]["test"]["models"]["talker"] =
            json!({ "context": 96_000, "output": 1024, "reasoning": true });
        config["providers"]["roles"] = roles(&provider, &["worker", "alternate"]);
        config["conversation"] = json!({ "enabled": true,
            "talker": { "provider": "test", "model": "talker", "reasoning": "low" },
            "worker": { "provider": "roles", "model": "worker", "reasoning": "high", "variant": "careful" } });
    });
    let mut sidecar = home.start();
    let worker = json!({ "provider": "roles", "model": "worker", "reasoning": "high",
        "variant": "careful", "contextWindow": 32_000 });
    has(&sidecar.of("status").await, worker);
    delegate.store(true, Ordering::SeqCst);
    let run = json!({ "type": "run", "prompt": "Investigate the sources.", "sessionId": CHAT });
    sidecar.send(run.clone()).await;
    worked(&mut sidecar).await;
    let (path, asked) = provider.of("worker")[0].clone();
    assert_eq!(path, "/roles/v1/chat/completions");
    has(
        &asked,
        json!({ "reasoning_effort": "high", "marker": "careful", "max_tokens": 512 }),
    );
    let (path, asked) = provider.of("talker")[0].clone();
    assert_eq!(
        (path.as_str(), &asked["reasoning_effort"]),
        ("/v1/chat/completions", &json!("low"))
    );
    sidecar
        .get(json!({ "type": "stop", "sessionId": CHAT }))
        .await;
    let choice =
        json!({ "sessionId": CHAT, "provider": "roles", "model": "alternate", "reasoning": "low" });
    choose(&mut sidecar, choice).await;
    let mut config =
        sidecar.get(json!({ "type": "settings.get" })).await["settings"]["config"].clone();
    config["conversation"]["enabled"] = false.into();
    sidecar
        .get(json!({ "type": "settings.save", "config": config }))
        .await;
    sidecar.end().await;

    let mut sidecar = home.start();
    assert_eq!(sidecar.of("status").await["model"], "m");
    delegate.store(true, Ordering::SeqCst);
    sidecar.send(run).await;
    worked(&mut sidecar).await;
    has(
        &provider.of("alternate")[0].1,
        json!({ "reasoning_effort": "low" }),
    );
    assert_eq!(info(&mut sidecar, CHAT).await["model"], "alternate");
    sidecar
        .get(json!({ "type": "stop", "sessionId": CHAT }))
        .await;
    sidecar.run("s_single", "Investigate the sources.").await;
    has(
        &provider.last(),
        json!({ "model": "m", "reasoning_effort": "medium" }),
    );
    sidecar.end().await;
}

#[tokio::test]
async fn a_subagent_works_on_the_model_of_its_role() {
    let task = json!({ "operation": "run", "agent": "researcher", "prompt": "Investigate." });
    let (provider, delegate) = delegating("task", task).await;
    let home = Home::with(&provider, |config| {
        config["providers"]["roles"] = roles(&provider, &["child", "definition"]);
        config["subagents"] = json!({ "dirs": ["agents"], "models": { "researcher":
            { "provider": "roles", "model": "child", "reasoning": "low", "variant": "careful" } } });
    });
    let agents = home.project.join("agents");
    std::fs::create_dir_all(&agents).unwrap();
    let researcher = json!({
        "name": "researcher", "description": "Investigates documents and sources.",
        "provider": "roles", "model": "definition", "allowedTools": ["read"],
        "permissions": [{ "action": "read", "policy": "allow" }],
        "budget": { "maxTurns": 4, "maxTokens": 16_000 }, "systemPrompt": "Investigate sources."
    });
    std::fs::write(agents.join("researcher.json"), researcher.to_string()).unwrap();
    let mut sidecar = home.start();
    sidecar.get(json!({ "type": "trust.accept" })).await;
    let settings = sidecar.get(json!({ "type": "settings.get" })).await["settings"].clone();
    let role = json!({ "id": "researcher", "name": "researcher",
        "description": "Investigates documents and sources." });
    assert!(
        settings["subagentRoles"]
            .as_array()
            .unwrap()
            .contains(&role),
        "{}",
        settings["subagentRoles"]
    );
    delegate.store(true, Ordering::SeqCst);
    sidecar.run(CHAT, "Investigate the sources.").await;
    let (path, asked) = provider.of("child")[0].clone();
    assert_eq!(path, "/roles/v1/chat/completions");
    has(
        &asked,
        json!({ "reasoning_effort": "low", "marker": "careful", "max_tokens": 512 }),
    );

    // Without a choice for the role its file decides.
    let mut config = settings["config"].clone();
    config["subagents"]["models"] = json!({});
    sidecar
        .get(json!({ "type": "settings.save", "config": config }))
        .await;
    delegate.store(true, Ordering::SeqCst);
    sidecar.run(CHAT, "Investigate the sources.").await;
    assert_eq!(provider.of("definition")[0].0, "/roles/v1/chat/completions");
    sidecar.end().await;
}
