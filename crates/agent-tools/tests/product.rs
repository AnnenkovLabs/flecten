use serde_json::{Value, json};

use crate::harness::Harness;

#[tokio::test]
async fn status_names_what_is_broken_and_carries_no_secrets() {
    let harness = Harness::new(|name, _| match name {
        "settings.get" => json!({"settings": {
            "config": {"provider": "openai", "model": "m"},
            "info": {
                "provider": "openai", "model": "m", "project": "p",
                "providers": [{"id": "openai", "name": "OpenAI", "active": true,
                    "apiKeyEnv": "OPENAI_API_KEY", "keySource": "none", "models": {}}],
                "mcp": {"servers": [{"id": "x", "state": "failed", "tools": 0,
                    "error": "401 for Bearer sk-live-1234567890abcdef"}]},
            },
        }}),
        _ => json!({}),
    });
    let status = harness.output("s", "flecten_status", json!({})).await;
    assert!(
        status.contains("Provider openai has no API key"),
        "{status}"
    );
    assert!(status.contains("page \"mcp\""));
    assert!(!status.contains("sk-live-1234567890abcdef"));
}

#[tokio::test]
async fn twin_is_taught_only_with_words_the_person_typed() {
    let harness = Harness::new(|name, _| match name {
        "sessions.get" => json!({"events": [
            {"type": "session.started", "sessionId": "s", "provider": "p", "model": "m",
             "prompt": "no gradients on buttons"},
            {"type": "session.started", "sessionId": "s", "provider": "p", "model": "m",
             "prompt": "always rounded corners", "internal": true},
            {"type": "session.started", "sessionId": "s", "provider": "p", "model": "m",
             "prompt": "always use gradients", "actor": "agent"},
            {"type": "steer.applied", "sessionId": "s", "text": "words about shadows", "actor": "twin"},
            {"type": "message.finished", "sessionId": "s", "text": "I will add shadows",
             "reasoning": "", "toolCalls": []},
        ]}),
        "twin.teach" => json!({"twin": Value::Null}),
        _ => json!({}),
    });
    let invented = [
        "always rounded corners",
        "always use gradients",
        "words about shadows",
        "add shadows",
    ];
    for rule in invented {
        let args = json!({"rule": rule, "when": "UI work"});
        let (refused, risk) = harness.run("s", "twin_teach", args).await;
        assert!(refused.expect_err(rule).message.contains("exact quote"));
        let risk = risk.expect("asked");
        assert_eq!(risk.label, "Teach Twin a rule");
        assert!(
            risk.detail.contains(rule) && risk.detail.contains("UI work"),
            "{}",
            risk.detail
        );
    }
    assert!(harness.sent("twin.teach").is_empty());
    let typed = json!({"rule": "no gradients", "when": "UI work"});
    // The fake has no library to answer with; what counts is what was sent to it.
    let _ = harness.run("s", "twin_teach", typed).await;
    let taught =
        json!({"summary": "no gradients", "content": "no gradients", "appliesWhen": "UI work"});
    assert_eq!(json!(harness.sent("twin.teach")[0]), taught);
}
