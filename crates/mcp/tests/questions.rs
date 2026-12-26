//! The questions of servers to the person.

use std::sync::{Arc, Mutex};

use fl_base::Abort;
use fl_mcp::{
    McpElicitationAction, McpElicitationBroker, McpElicitationMode, McpElicitationResponse,
};
use serde_json::{Value, json};

fn form() -> Value {
    json!({
        "message": "What is your name?",
        "requestedSchema": {"type": "object", "properties": {"name": {"type": "string"}}, "required": ["name"]}
    })
}

const CANCEL: McpElicitationResponse = McpElicitationResponse {
    action: McpElicitationAction::Cancel,
    content: None,
};

#[tokio::test]
async fn an_answer_reaches_the_server_only_when_it_fits() {
    let broker = McpElicitationBroker::new();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let counts = seen.clone();
    let _changes = broker.on_change(Arc::new(move |list| {
        counts.lock().unwrap().push(list.len())
    }));
    let asked = broker.request("docs", form(), &Abort::new());
    let question = serde_json::to_value(&broker.pending()[0]).unwrap();
    assert_eq!(question["id"], "elicit_1");
    assert_eq!(
        (&question["server"], &question["mode"]),
        (&json!("docs"), &json!("form"))
    );
    assert_eq!(question["requestedSchema"], form()["requestedSchema"]);

    for wrong in [
        json!({"action": "maybe"}),
        json!({"action": "accept"}),
        json!({"action": "accept", "content": {"name": 1}}),
        json!({"action": "accept", "content": {"name": {"first": "Sasha"}}}),
    ] {
        assert!(broker.answer("elicit_1", wrong).is_err());
    }
    assert!(
        !broker
            .answer("elicit_9", json!({"action": "decline"}))
            .unwrap()
    );
    assert!(
        broker
            .answer(
                "elicit_1",
                json!({"action": "accept", "content": {"name": "Sasha"}})
            )
            .unwrap()
    );
    assert_eq!(asked.await.unwrap().content.unwrap()["name"], "Sasha");
    assert!(broker.pending().is_empty());
    assert_eq!(*seen.lock().unwrap(), [1, 0]);
}

#[tokio::test]
async fn a_cancelled_question_leaves_the_others_open() {
    let broker = McpElicitationBroker::new();
    let abort = Abort::new();
    let first = broker.request("docs", form(), &Abort::new());
    let second = broker.request("other", form(), &abort);
    let third = broker.request("other", form(), &Abort::new());
    assert!(broker.cancel("elicit_1"));
    assert_eq!(first.await.unwrap(), CANCEL);
    abort.cancel();
    assert_eq!(second.await.unwrap(), CANCEL);
    // Nobody waits any more.
    drop(third);
    assert!(broker.pending().is_empty());

    let last = broker.request("docs", form(), &Abort::new());
    assert_eq!(broker.cancel_server("docs"), 1);
    assert_eq!(last.await.unwrap(), CANCEL);
}

#[tokio::test]
async fn bad_and_too_many_questions_are_refused() {
    let broker = McpElicitationBroker::new();
    let never = Abort::new();
    let no_form = json!({"message": "a", "requestedSchema": {"type": "string"}});
    let no_address = json!({"mode": "url", "message": "a", "url": "not an address"});
    let forged = json!({"mode": "sign_in", "message": "a"});
    for wrong in [
        json!({"message": ""}),
        json!({"message": "a"}),
        no_form,
        no_address,
        forged,
    ] {
        assert!(
            broker.request("docs", wrong.clone(), &never).await.is_err(),
            "{wrong}"
        );
    }
    let open: Vec<_> = (0..16)
        .map(|_| broker.request("docs", form(), &never))
        .collect();
    let error = broker.request("docs", form(), &never).await.unwrap_err();
    assert!(error.message.contains("16 pending requests"));
    broker.close();
    for asked in open {
        assert_eq!(asked.await.unwrap(), CANCEL);
    }
    assert!(broker.request("docs", form(), &never).await.is_err());
}

#[tokio::test]
async fn an_address_to_open_needs_no_id() {
    let broker = McpElicitationBroker::new();
    let asked = json!({"mode": "url", "message": "Pay here", "url": "https://example.com/pay"});
    let answer = broker.request("docs", asked, &Abort::new());
    let question = broker.pending().remove(0);
    assert_eq!(
        (question.mode, question.elicitation_id),
        (McpElicitationMode::Url, None)
    );
    assert_eq!(question.url.as_deref(), Some("https://example.com/pay"));
    assert!(
        broker
            .answer(&question.id, json!({"action": "accept"}))
            .unwrap()
    );
    assert_eq!(answer.await.unwrap().action, McpElicitationAction::Accept);
}
