use serde_json::{Value, json};

use crate::provider::{Provider, Turn, answer, serve};
use crate::support::{CHAT, Home, Sidecar};

async fn run(sidecar: &mut Sidecar, provider: &Provider) -> String {
    let before = provider.requests.lock().unwrap().len();
    sidecar
        .send(json!({ "type": "run", "prompt": "Go", "sessionId": CHAT }))
        .await;
    sidecar.of("session.finished").await;
    let requests = provider.requests.lock().unwrap();
    Value::from(requests[before..].to_vec()).to_string()
}

#[tokio::test]
async fn a_skill_limits_the_calls_beside_it_and_after_a_restart_until_released() {
    let skill = json!({ "name": "reader" });
    let release = json!({ "name": "reader", "action": "deactivate" });
    let touch = |name: &str| json!({ "command": format!("touch {name}") });
    let provider = serve(vec![
        Turn::Calls(vec![("skill", skill), ("bash", touch("first"))]),
        Turn::Text("Done."),
        Turn::Tool("bash", touch("second")),
        Turn::Text("Done."),
        Turn::Calls(vec![("skill", release), ("bash", touch("third"))]),
        Turn::Text("Done."),
    ])
    .await;
    let home = Home::new(&provider);
    let folder = home.dir.join(".flecten/skills/reader");
    std::fs::create_dir_all(&folder).unwrap();
    let text = "---\nname: reader\ndescription: Read\nallowed-tools: read\n---\nRead only.";
    std::fs::write(folder.join("SKILL.md"), text).unwrap();

    let mut sidecar = home.start();
    sidecar.get(json!({ "type": "trust.accept" })).await;
    let seen = run(&mut sidecar, &provider).await;
    assert!(seen.contains("does not allow tool"), "{seen}");
    sidecar.end().await;

    let mut sidecar = home.start();
    let seen = run(&mut sidecar, &provider).await;
    assert!(seen.matches("does not allow tool").count() >= 2, "{seen}");
    run(&mut sidecar, &provider).await;
    sidecar.end().await;

    let made = |name: &str| home.project.join(name).exists();
    assert_eq!(
        (made("first"), made("second"), made("third")),
        (false, false, true)
    );
}

const CARD: &str = r#"{"situations":["s"],"changes":"c","notFor":[],"closest":[],"when":"Use when alpha is needed."}"#;

#[tokio::test]
async fn a_written_card_replaces_the_description_and_cancelling_keeps_it() {
    // The card of `beta` is never answered.
    let provider = answer(|request| match request.to_string() {
        text if text.contains("Alpha body") => Turn::Text(CARD),
        text if text.contains("Beta body") => Turn::Silence,
        _ => Turn::Text("Done."),
    })
    .await;
    let home = Home::new(&provider);
    home.opened().await;
    for (name, body) in [("alpha", "Alpha body"), ("beta", "Beta body")] {
        let folder = home.project.join(".flecten/skills").join(name);
        std::fs::create_dir_all(&folder).unwrap();
        let text = format!("---\nname: {name}\ndescription: About {name}\n---\n{body}");
        std::fs::write(folder.join("SKILL.md"), text).unwrap();
    }
    let mut sidecar = home.start();
    sidecar.get(json!({ "type": "trust.accept" })).await;
    let write = json!({ "type": "skills.cards.write",
        "model": { "provider": "test", "model": "m" } });
    let started = sidecar.get(write.clone()).await;
    assert_eq!(started["skillCards"]["state"], "writing", "{started}");
    loop {
        let now = sidecar.get(json!({ "type": "skills.cards" })).await;
        if now["skillCards"]["ready"][0]["name"] == "alpha" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    let again = sidecar.ask(write).await;
    assert!(again.to_string().contains("already"), "{again}");
    let stopped = sidecar.get(json!({ "type": "skills.cards.cancel" })).await;
    let cards = &stopped["skillCards"];
    assert_eq!(
        (&cards["state"], &cards["missing"], &cards["failed"]),
        (&json!("cancelled"), &json!(["beta"]), &json!([])),
    );
    let seen = run(&mut sidecar, &provider).await;
    assert!(
        seen.contains("`alpha`: Use when alpha is needed."),
        "{seen}"
    );
    sidecar.end().await;
}
