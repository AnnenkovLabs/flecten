use std::sync::Arc;
use std::time::Duration;

use fl_events::message::{ImagePart, Message, UserMessage};
use fl_events::provider::ModelRequest;
use fl_ports::ModelProvider;
use fl_provider_wire::{FailureKind, Origin};
use tokio::time::sleep;

use crate::lab::{ask, config, failing, failover, request, saying, story};
use crate::support::{Turns, detail};

#[tokio::test(start_paused = true)]
async fn a_fallback_answers_and_says_why() {
    let (primary, backup) = (
        Turns::new("primary", [failing(429)]),
        Turns::new("backup", [saying("ok")]),
    );
    let provider = failover(config(0, 3), &primary, &backup);
    assert_eq!(
        (provider.id(), provider.model(), provider.last_used()),
        ("primary", "p-model", None)
    );
    assert_eq!(story(&provider).await, ["backup/b-model: rate_limit", "ok"]);
    assert_eq!(
        provider.last_used(),
        Some(("backup".into(), "b-model".into()))
    );
    assert_eq!(
        backup.requests.lock().expect("requests")[0].model,
        "b-model"
    );

    let (primary, backup) = (
        Turns::new("primary", [saying("ok")]),
        Turns::new("backup", []),
    );
    assert_eq!(
        story(&failover(config(0, 3), &primary, &backup)).await,
        ["ok"]
    );
    assert_eq!(backup.calls(), 0);
}

#[tokio::test(start_paused = true)]
async fn the_budget_is_spent_first_and_refilled_by_the_primary_model() {
    let turns = [
        failing(500),
        failing(500),
        failing(500),
        saying("back"),
        failing(500),
    ];
    let (primary, backup) = (
        Turns::new("primary", turns),
        Turns::new("backup", [saying("ok")]),
    );
    let provider = failover(config(1, 10), &primary, &backup);
    let fallback = ["backup/b-model: server", "ok"];
    assert_eq!(story(&provider).await, fallback);
    assert_eq!(primary.calls(), 2);
    assert_eq!(story(&provider).await, fallback);
    assert_eq!(primary.calls(), 3);
    assert_eq!(story(&provider).await, ["back"]);
    assert_eq!(story(&provider).await, fallback);
    assert_eq!(primary.calls(), 6);
}

#[tokio::test(start_paused = true)]
async fn a_target_that_keeps_failing_rests() {
    let turns = [failing(500), saying("back")];
    let (primary, backup) = (
        Turns::new("primary", turns),
        Turns::new("backup", [saying("ok")]),
    );
    let provider = failover(config(0, 1), &primary, &backup);
    assert_eq!(story(&provider).await, ["backup/b-model: server", "ok"]);
    assert_eq!(
        story(&provider).await,
        ["backup/b-model: circuit_open", "ok"]
    );
    assert_eq!(primary.calls(), 1);
    sleep(Duration::from_secs(31)).await;
    assert_eq!(story(&provider).await, ["back"]);
}

#[tokio::test(start_paused = true)]
async fn when_every_target_rests_the_real_failure_is_reported() {
    let (primary, backup) = (
        Turns::new("primary", [failing(500)]),
        Turns::new("backup", [failing(502)]),
    );
    let provider = failover(config(0, 1), &primary, &backup);
    for calls in 1..=2 {
        let error = ask(&provider, request())
            .await
            .pop()
            .expect("an end")
            .expect_err("a failure");
        assert_eq!(
            (error.message.as_str(), error.status()),
            ("status 502", Some(502))
        );
        assert_eq!(detail(&error).origin, Origin::Failover(FailureKind::Server));
        assert!(error.retry().allowed);
        assert_eq!([primary.calls(), backup.calls()], [calls, calls]);
    }
}

#[tokio::test(start_paused = true)]
async fn a_blind_fallback_gets_notes_instead_of_images() {
    let part = |media_type: &str, path: Option<&str>| ImagePart {
        media_type: media_type.into(),
        inline: None,
        path: path.map(Into::into),
        data: "AAAA".into(),
        name: path.map(|_| "cat.png".into()),
        at_seconds: None,
        estimated_tokens: None,
    };
    let images = vec![
        part("image/png", Some("/home/cat.png")),
        part("application/pdf", None),
        part("image/jpeg", None),
    ];
    let user = UserMessage {
        content: "look".into(),
        images: Some(images),
        ..Default::default()
    };
    let messages = Arc::new(vec![Message::User(Box::new(user))]);
    let (primary, backup) = (
        Turns::new("primary", [failing(500)]),
        Turns::new("backup", [saying("ok")]),
    );
    let provider = failover(config(0, 3), &primary, &backup);
    ask(
        &provider,
        ModelRequest {
            messages,
            ..request()
        },
    )
    .await;

    let requests = backup.requests.lock().expect("requests");
    let Message::User(user) = &requests[0].messages[0] else {
        panic!("not a user message")
    };
    assert_eq!(
        user.content,
        "look\n\n[Image \"cat.png\" omitted: fallback model \"b-model\" does not support image \
         input (path: /home/cat.png)]\n\n[Image \"image\" omitted: fallback model \"b-model\" does \
         not support image input]"
    );
    let kept = user.images.as_deref().expect("the document");
    assert_eq!(
        (kept.len(), kept[0].media_type.as_str()),
        (1, "application/pdf")
    );
    let sent = primary.requests.lock().expect("requests");
    assert!(matches!(&sent[0].messages[0], Message::User(user) if user.content == "look"));
}
