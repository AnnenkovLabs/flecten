//! A chat that goes on while its ChatGPT account changes.

use axum::http::StatusCode;
use fl_base::time::now_ms;
use fl_events::Message;
use fl_events::provider::ModelEvent;
use fl_proto::reasoning_effort::ReasoningEffort;
use fl_provider_runtime::{StoredAccounts, update_accounts};
use serde_json::{Value, json};

use crate::chatgpt::{Fake, account, answer, reply};
use crate::registry::registry;
use crate::support::{collect, events, request, text};

impl Fake {
    async fn say(&self, messages: Value, effort: ReasoningEffort) -> Vec<ModelEvent> {
        let registry = registry().with_pool(self.pool.clone());
        let active = registry.create_provider(&self.config, None).unwrap();
        let mut ask = request("gpt-test");
        ask.messages = serde_json::from_value::<Vec<Message>>(messages)
            .unwrap()
            .into();
        ask.reasoning = Some(effort);
        ask.prompt_cache_key = Some("chat-1".to_owned());
        collect(&active.provider, ask).await.unwrap()
    }

    fn bodies(&self) -> Vec<Value> {
        let log = self.log.lock().unwrap();
        let calls = log
            .iter()
            .filter(|seen| seen.path == "/api/codex/responses");
        calls.map(|seen| seen.json()).collect()
    }
}

#[tokio::test]
async fn a_limit_inside_the_answer_moves_on_too() {
    let fake = Fake::start(|seen| {
        if seen.header("chatgpt-account-id") != "acct-a11" {
            return answer();
        }
        let error = json!({"code": "usage_limit_reached", "message": "limit reached",
            "resets_at": now_ms() / 1000 + 600});
        events(&[json!({"type": "response.failed", "response": {"error": error}})])
    })
    .await;
    fake.pool.add(account("a11")).await.unwrap();
    fake.pool.add(account("b11")).await.unwrap();
    assert_eq!(fake.run().await.unwrap(), "done");
    assert_eq!(fake.accounts_asked(), ["acct-a11", "acct-b11"]);
}

#[tokio::test]
async fn a_refused_account_gives_way_to_one_that_another_process_added() {
    let fake = Fake::start(|seen| match seen.header("chatgpt-account-id") {
        "acct-a12" => reply(StatusCode::FORBIDDEN, &json!({})),
        _ => answer(),
    })
    .await;
    fake.pool.add(account("a12")).await.unwrap();
    let sign_in = |stored: &mut StoredAccounts| stored.accounts.push(account("b12"));
    update_accounts(&fake.folder, Box::new(sign_in))
        .await
        .unwrap();
    assert_eq!(fake.run().await.unwrap(), "done");
    assert_eq!(fake.run().await.unwrap(), "done");
    assert_eq!(fake.accounts_asked(), ["acct-a12", "acct-b12", "acct-b12"]);
}

/// What one account sealed cannot be opened by another.
#[tokio::test]
async fn another_account_gets_the_history_without_sealed_items() {
    let fake = Fake::start(|_| answer()).await;
    fake.pool.add(account("b13")).await.unwrap();
    let earlier = json!({"kind": "openai-responses", "account": "acct-a13:user-a13", "items": [
        {"type": "reasoning", "id": "rs_0", "encrypted_content": "sealed"},
        {"type": "message", "id": "msg_0", "role": "assistant", "content": []}]});
    let history = json!([{"role": "user", "content": "one"},
        {"role": "assistant", "content": "earlier", "reasoning": "", "toolCalls": [], "providerData": earlier},
        {"role": "user", "content": "two"}]);
    let events = fake.say(history, ReasoningEffort::Low).await;
    assert_eq!(text(&events), "done");
    let body = &fake.bodies()[0];
    let input = body["input"].as_array().unwrap();
    assert!(
        input
            .iter()
            .all(|item| item["type"] != "reasoning" && item.get("id").is_none()),
        "{body}"
    );
    assert!(body.get("max_output_tokens").is_none());
    let log = fake.log.lock().unwrap();
    let call = log
        .iter()
        .find(|seen| seen.path == "/api/codex/responses")
        .unwrap();
    assert_eq!(call.header("session-id"), "chat-1");
}

#[tokio::test]
async fn a_new_reasoning_level_keeps_the_cached_beginning() {
    let mut fake = Fake::start(|_| {
        events(&[
            json!({"type": "response.output_item.done", "item": {"type": "reasoning", "id": "rs_1",
                "encrypted_content": "sealed", "summary": []}}),
            json!({"type": "response.output_text.delta", "delta": "done"}),
            json!({"type": "response.output_item.done", "item": {"type": "message", "id": "msg_1",
                "role": "assistant", "content": [{"type": "output_text", "text": "done"}]}}),
            json!({"type": "response.completed", "response": {"status": "completed"}}),
        ])
    })
    .await;
    let model = json!({"reasoning": true, "reasoningLevels": ["low", "high"], "promptCache": true,
        "compat": {"effortUpdates": true}});
    let provider = &mut fake.config.providers["chatgpt"];
    provider.models["gpt-test"] = serde_json::from_value(model).unwrap();
    fake.pool.add(account("a14")).await.unwrap();
    let first = json!({"role": "user", "content": "one", "effort": "low"});
    let reply = fake.say(json!([first]), ReasoningEffort::Low).await;
    let data = reply.into_iter().find_map(|event| match event {
        ModelEvent::ProviderData { data } => Some(data),
        _ => None,
    });
    let answer = json!({"role": "assistant", "content": "done", "reasoning": "", "toolCalls": [], "providerData": data.unwrap()});
    let second = json!({"role": "user", "content": "two", "effort": "high"});
    fake.say(json!([first, answer, second]), ReasoningEffort::High)
        .await;

    let bodies = fake.bodies();
    let (before, after) = (&bodies[0], &bodies[1]);
    assert_eq!(after["prompt_cache_key"], "chat-1");
    assert_eq!(after["prompt_cache_key"], before["prompt_cache_key"]);
    assert_eq!(after["reasoning"], before["reasoning"]);
    let (start, whole) = (
        before["input"].as_array().unwrap(),
        after["input"].as_array().unwrap(),
    );
    assert_eq!(&whole[..start.len()], &start[..]);
    assert!(whole.iter().any(|item| item["type"] == "reasoning"));
    let update = json!({"type": "configuration_update", "reasoning": {"effort": "high"}});
    assert_eq!(whole[whole.len() - 2], update);
}
