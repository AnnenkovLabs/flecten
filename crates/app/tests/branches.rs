//! What the model gets after a message was edited or another version of it was chosen.

use serde_json::{Value, json};

use crate::attachments::PNG;
use crate::provider::{Provider, serve};
use crate::support::{CHAT, Home, Sidecar};

async fn versions(sidecar: &mut Sidecar) -> Value {
    let get = json!({ "type": "sessions.get", "id": CHAT, "versionsOnly": true });
    let mut answer = sidecar.get(get).await;
    let versions = answer["messageVersions"].take();
    let fields: Vec<_> = answer.as_object().unwrap().keys().cloned().collect();
    assert!(!fields.contains(&"events".to_owned()), "{fields:?}");
    versions
}

/// Edits the message with this number and waits for the new answer.
async fn edit(sidecar: &mut Sidecar, number: usize, text: &str, more: Value) {
    let message = versions(sidecar).await[number]["messageId"].clone();
    let mut edit = json!({ "type": "sessions.edit", "id": CHAT, "messageId": message, "text": text,
        "acknowledgeOnly": true });
    edit.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    let answer = sidecar.get(edit).await;
    assert_eq!(
        (answer.get("events"), answer.get("messageVersions")),
        (None, None)
    );
    assert_eq!(sidecar.finished(CHAT).await["stopReason"], "end");
}

async fn choose(sidecar: &mut Sidecar, number: usize, version: usize) {
    let message = &versions(sidecar).await[number];
    let choose = json!({ "type": "sessions.branch", "id": CHAT, "messageId": message["messageId"],
        "variantId": message["variants"][version], "acknowledgeOnly": true });
    let answer = sidecar.get(choose).await;
    assert_eq!(
        (answer.get("events"), answer.get("messageVersions")),
        (None, None)
    );
    assert_eq!(versions(sidecar).await[number]["current"], version + 1);
}

/// Every part has to be in the last request, or none of them.
fn sent(provider: &Provider, shown: &[&str], hidden: &[&str]) {
    let request = provider.last().to_string();
    for part in shown {
        assert!(request.contains(part), "{part} is missing");
    }
    for part in hidden {
        assert!(!request.contains(part), "{part} is hidden from the model");
    }
}

#[tokio::test]
async fn the_model_sees_only_the_chosen_branch_also_after_a_restart() {
    let provider = serve(Vec::new()).await;
    let home = Home::new(&provider);
    let mut sidecar = home.start();
    for text in ["first-kept  exact\n", "middle-original", "suffix-original"] {
        sidecar.run(CHAT, text).await;
    }
    edit(&mut sidecar, 1, "middle-revised  \n", json!({})).await;
    sent(
        &provider,
        &["first-kept  exact", "middle-revised"],
        &["middle-original", "suffix-original"],
    );
    sidecar.run(CHAT, "suffix-revised").await;
    choose(&mut sidecar, 1, 0).await;
    sidecar.run(CHAT, "original-continued").await;
    sent(
        &provider,
        &["middle-original", "suffix-original"],
        &["middle-revised", "suffix-revised"],
    );
    choose(&mut sidecar, 1, 1).await;
    edit(&mut sidecar, 1, "middle-third", json!({})).await;
    edit(&mut sidecar, 0, "first-revised", json!({})).await;
    sent(
        &provider,
        &["first-revised"],
        &["first-kept", "middle-third"],
    );
    choose(&mut sidecar, 0, 0).await;
    sidecar.end().await;

    let mut sidecar = home.start();
    assert_eq!(versions(&mut sidecar).await[1]["current"], 3);
    sidecar.run(CHAT, "after-restart").await;
    let hidden = [
        "middle-original",
        "suffix-original",
        "middle-revised",
        "suffix-revised",
        "first-revised",
    ];
    sent(
        &provider,
        &["first-kept", "middle-third", "after-restart"],
        &hidden,
    );
    sidecar.end().await;
}

#[tokio::test]
async fn an_edit_runs_with_what_the_composer_has_now() {
    let provider = serve(Vec::new()).await;
    let home = Home::with(&provider, |config| {
        let input = json!({ "input": ["text", "image"] });
        config["providers"]["test"]["models"] = json!({
            "m": { "context": 128_000, "output": 1024, "modalities": input },
            "other": { "context": 128_000, "output": 1024, "modalities": input, "reasoning": true,
                "reasoningMode": "effort", "reasoningLevels": ["low", "high"] },
        });
    });
    use base64::Engine as _;
    let picture = base64::engine::general_purpose::STANDARD
        .decode(PNG)
        .unwrap();
    for (name, bytes) in [
        ("old.png", picture.as_slice()),
        ("old.txt", b"old-file"),
        ("new.txt", b"new-file"),
    ] {
        std::fs::write(home.project.join(name), bytes).unwrap();
    }
    let context = |text: &str| json!([{ "kind": "selection", "source": "editor", "label": "Lines", "text": text }]);
    let mut sidecar = home.start();
    let text = "same message  \n";
    let first =
        json!({ "attachments": ["old.png", "old.txt"], "contexts": context("old-context") });
    sidecar.run_with(CHAT, text, first).await;
    sent(
        &provider,
        &["data:image/png", "old-file", "old-context"],
        &[],
    );
    let choice = json!({ "type": "model.set", "sessionId": CHAT, "provider": "test", "model": "other",
        "reasoning": "high" });
    sidecar.get(choice).await;

    let new = json!({ "attachments": ["new.txt"], "contexts": context("new-context"), "reasoning": "low" });
    edit(&mut sidecar, 0, text, new).await;
    sent(
        &provider,
        &["new-file", "new-context"],
        &["data:image/png", "old-file", "old-context"],
    );
    let request = provider.last();
    assert_eq!(
        (&request["model"], &request["reasoning_effort"]),
        (&json!("other"), &json!("low"))
    );

    let message = versions(&mut sidecar).await[0]["messageId"].clone();
    let refused = async |sidecar: &mut Sidecar, field: &str, value: Value| {
        let mut edit =
            json!({ "type": "sessions.edit", "id": CHAT, "messageId": message, "text": text });
        edit[field] = value;
        let answer = sidecar.ask(edit).await;
        assert_eq!(answer["ok"], false, "{field}");
        answer["error"].as_str().unwrap().to_owned()
    };
    let missing = refused(&mut sidecar, "attachments", json!(["missing.png"])).await;
    assert!(missing.contains("Cannot read attachment"), "{missing}");
    refused(&mut sidecar, "attachments", json!("invalid")).await;
    refused(
        &mut sidecar,
        "retainedAttachments",
        json!(["saved_unknown"]),
    )
    .await;
    assert_eq!(
        versions(&mut sidecar).await[0]["current"],
        2,
        "a refused edit adds no version"
    );

    edit(
        &mut sidecar,
        0,
        text,
        json!({ "attachments": [], "contexts": [] }),
    )
    .await;
    sent(
        &provider,
        &[],
        &[
            "data:image/png",
            "new-file",
            "old-file",
            "new-context",
            "old-context",
        ],
    );
    assert_eq!(provider.last()["reasoning_effort"], "high");

    choose(&mut sidecar, 0, 0).await;
    std::fs::remove_file(home.project.join("old.txt")).unwrap();
    let chips = versions(&mut sidecar).await[0]["attachments"].clone();
    let shown = |chips: &Value| -> Vec<(String, String)> {
        let text = |value: &Value| value.as_str().unwrap().to_owned();
        chips
            .as_array()
            .unwrap()
            .iter()
            .map(|c| (text(&c["name"]), text(&c["kind"])))
            .collect()
    };
    let pairs = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(name, kind)| ((*name).to_owned(), (*kind).to_owned()))
            .collect()
    };
    assert_eq!(
        shown(&chips),
        pairs(&[("old.png", "image"), ("old.txt", "text"), ("Lines", "text")])
    );
    let texts: Vec<_> = chips
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["kind"] == "text")
        .map(|c| c["id"].clone())
        .collect();
    let mixed = json!({ "retainedAttachments": texts, "attachments": ["new.txt"] });
    edit(&mut sidecar, 0, text, mixed).await;
    sent(
        &provider,
        &["old-file", "old-context", "new-file"],
        &["data:image/png"],
    );
    let chips = versions(&mut sidecar).await[0]["attachments"].clone();
    assert_eq!(
        shown(&chips),
        pairs(&[("old.txt", "text"), ("new.txt", "text"), ("Lines", "text")])
    );
    edit(&mut sidecar, 0, text, json!({ "retainedAttachments": [] })).await;
    sent(&provider, &[], &["old-file", "old-context", "new-file"]);
    sidecar.end().await;
}

#[tokio::test]
async fn an_edited_message_has_a_mode_of_its_own() {
    let provider = serve(Vec::new()).await;
    let home = Home::new(&provider);
    let mut sidecar = home.start();
    sidecar.run(CHAT, "first").await;
    edit(
        &mut sidecar,
        0,
        "first, quickly",
        json!({ "difficulty": "flash" }),
    )
    .await;
    sent(&provider, &["## Difficulty: Flash"], &[]);
    choose(&mut sidecar, 0, 0).await;
    sidecar.run(CHAT, "second").await;
    sent(&provider, &["first", "second"], &["## Difficulty"]);
    sidecar.end().await;
}
