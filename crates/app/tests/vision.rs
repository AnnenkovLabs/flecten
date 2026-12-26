use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use crate::attachments::PNG;
use crate::provider::{Turn, answer};
use crate::support::{CHAT, Home};

/// Answers like a model that sees, one that does not, and one that reads the file it is told of.
fn turn(request: &Value) -> Turn {
    let text = request["messages"].to_string();
    let read = |path: &str, focus: Option<&str>| {
        let mut args = json!({ "path": path });
        if let Some(focus) = focus {
            args["focus"] = focus.into();
        }
        Turn::Tool("read", args)
    };
    match request["model"].as_str().unwrap() {
        "cheap-eyes" if text.contains("Inspect the error") => {
            Turn::Text("Focused: it says permission denied.")
        }
        "cheap-eyes" => Turn::Text("Screenshot: a red error beside the Save button."),
        "blind" if text.contains("Check  this") && !text.contains("local.png") => {
            read("local.png", Some("Inspect the error"))
        }
        "native"
            if !text
                .split("Look directly")
                .last()
                .unwrap()
                .contains("local.png") =>
        {
            read("local.png", None)
        }
        _ => Turn::Text("Done."),
    }
}

fn read_fields(request: &Value) -> Value {
    let tools = request["tools"].as_array().unwrap();
    let read = tools
        .iter()
        .find(|tool| tool["function"]["name"] == "read")
        .unwrap();
    read["function"]["parameters"]["properties"].clone()
}

#[tokio::test]
async fn a_model_without_eyes_gets_a_description_from_the_cheapest_one_that_sees() {
    let provider = answer(turn).await;
    let home = Home::with(&provider, |config| {
        config["provider"] = "test".into();
        config["model"] = "blind".into();
        let eyes = |tools: bool, input: f64| {
            json!({ "vision": true, "tools": tools, "context": 128_000, "output": 1024,
                "cost": { "input": input, "output": input * 2.0 } })
        };
        config["providers"]["test"]["models"] = json!({
            "blind": { "vision": false, "context": 128_000, "output": 1024, "cost": { "input": 1, "output": 2 } },
            "cheap-eyes": eyes(false, 0.1), "expensive-eyes": eyes(true, 5.0), "native": eyes(true, 9.0)
        });
    });
    let image = STANDARD.decode(PNG).unwrap();
    std::fs::write(home.project.join("local.png"), &image).unwrap();
    let pasted = home.dir.join("screenshot.png");
    std::fs::write(&pasted, &image).unwrap();
    let mut sidecar = home.start();
    let sent = json!({ "type": "run", "prompt": "Check  this\n", "sessionId": CHAT, "attachments": [pasted] });
    sidecar.send(sent).await;
    let mut seen = Vec::new();
    loop {
        let message = sidecar.next().await.unwrap();
        if message["type"] == "session.finished" {
            break;
        }
        seen.push(message);
    }
    // The service of this test never tells what a request used.
    let counted = seen
        .iter()
        .filter(|m| m["type"] == "usage.unavailable" && m["purpose"] == "vision");
    assert_eq!(counted.count(), 2);
    let eyes: Vec<Value> = provider
        .of("cheap-eyes")
        .into_iter()
        .map(|(_, request)| request)
        .collect();
    assert_eq!(eyes.len(), 2);
    assert!(
        eyes[0]
            .to_string()
            .contains(&format!("data:image/png;base64,{PNG}"))
    );
    assert!(eyes[1].to_string().contains("Inspect the error"));
    let blind: Vec<Value> = provider
        .of("blind")
        .into_iter()
        .map(|(_, request)| request)
        .collect();
    assert!(
        blind
            .iter()
            .all(|request| !request.to_string().contains(PNG))
    );
    assert!(blind[0].to_string().contains("Screenshot: a red error"));
    assert!(
        blind[1]
            .to_string()
            .contains("Focused: it says permission denied")
    );
    assert!(read_fields(&blind[0]).get("focus").is_some());

    let saved = sidecar
        .get(json!({ "type": "sessions.get", "id": CHAT }))
        .await;
    let started = saved["events"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["type"] == "session.started")
        .unwrap();
    assert_eq!(started["prompt"], "Check  this\n");
    assert!(!saved.to_string().contains(PNG));
    // The model is told of the copy that stays, not of the pasted file that goes away.
    let id = started["attachments"][0]["id"].as_str().unwrap();
    let kept = home
        .project
        .join(format!(".flecten/sessions/{CHAT}/attachments/{id}.bin"));
    let told = json!(fl_base::paths::resolve(&kept)).to_string();
    assert!(blind[0].to_string().contains(told.trim_matches('"')));
    assert_eq!(std::fs::read(kept).unwrap(), image);

    let waiting = json!({ "type": "steer", "sessionId": CHAT, "text": "Queued image", "attachments": [pasted] });
    sidecar.get(waiting).await;
    sidecar.end().await;
    std::fs::remove_file(&pasted).unwrap();
    let mut sidecar = home.start();
    assert_eq!(sidecar.run(CHAT, "Continue").await["stopReason"], "end");
    let asked = provider.of("blind").pop().unwrap().1.to_string();
    let queued = asked.split("Queued image").nth(1).unwrap();
    assert!(queued.contains("Screenshot: a red error"));

    let switch =
        json!({ "type": "model.set", "sessionId": CHAT, "provider": "test", "model": "native" });
    sidecar.get(switch).await;
    sidecar.run(CHAT, "Look directly").await;
    let native = provider.of("native").pop().unwrap().1;
    assert!(
        native
            .to_string()
            .contains(&format!("data:image/png;base64,{PNG}"))
    );
    assert!(read_fields(&native).get("focus").is_none());
    sidecar.end().await;
}
