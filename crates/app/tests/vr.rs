//! What the headset client asks: a spoken reply and a picture of it.

use serde_json::json;

use crate::provider::{Turn, serve};
use crate::support::{CHAT, Home};

#[tokio::test]
async fn a_scene_is_asked_beside_the_chat_and_paid_by_it() {
    let provider = serve(vec![
        Turn::Text("Hello."),
        Turn::Text("Here:\n```js\nscene.add(cube)\n```"),
        Turn::Text("none"),
    ])
    .await;
    let home = Home::new(&provider);
    let mut sidecar = home.start();
    sidecar
        .run_with(CHAT, "Hi", json!({ "surface": "vr" }))
        .await;
    assert!(provider.last().to_string().contains("wearing a VR headset"));

    let scene = json!({ "type": "vr.scene", "id": "00000000-0000-4000-8000-000000000001",
        "sessionId": CHAT, "question": "What?", "answer": "A cube.", "language": "uk" });
    let reply = sidecar.get(scene.clone()).await;
    assert_eq!(reply["code"], "scene.add(cube)");
    let asked = provider.last();
    assert!(asked.get("tools").is_none_or(|tools| tools == &json!([])));
    let told = asked["messages"].to_string();
    assert!(told.contains("## You answered\\n\\nA cube.\\n\\n## Language\\n\\nuk"));
    assert!(sidecar.get(scene).await["code"].is_null());

    let refused = sidecar
        .ask(json!({ "type": "vr.scene", "id": "x", "question": "", "answer": "" }))
        .await;
    assert_eq!(refused["ok"], false, "{refused}");
    sidecar.end().await;
    let journal = journal(&home.dir);
    assert!(journal.contains("\"surface\":\"vr\""));
    assert!(journal.contains("vr_scene"), "{journal}");
}

#[tokio::test]
async fn a_scene_has_its_own_model_is_mended_and_counts_in_the_budget() {
    let provider = serve(vec![Turn::Billed(
        "A table.\n\n```js\nplaceCube();\n```\n\n```js\nignored();\n```",
        12,
        4,
    )])
    .await;
    let home = Home::with(&provider, |config| {
        config["providers"]["test"]["models"]["mini"] =
            json!({ "name": "Mini", "context": 32_000, "output": 1024, "tools": false });
        config["vr"] = json!({ "scene": { "provider": "test", "model": "mini" } });
    });
    let mut sidecar = home.start();
    let scene = json!({ "type": "vr.scene", "id": "00000000-0000-4000-8000-000000000002",
        "sessionId": CHAT, "question": "Show a cube.", "answer": "Here it is.",
        "previous": { "code": "oldCube();", "error": "Unknown function." }, "language": "en-GB" });
    assert_eq!(sidecar.get(scene).await["code"], "placeCube();");
    let asked = provider.last();
    assert_eq!(
        (&asked["model"], &asked["max_tokens"]),
        (&json!("mini"), &json!(1024)),
        "{asked}"
    );
    let prompt = include_str!("../../../prompts/vr-scene.md").trim();
    let told = "## The person said\n\nShow a cube.\n\n## You answered\n\nHere it is.\
                \n\n## Your previous scene\n\n```js\noldCube();\n```\n\n## It failed with\
                \n\nUnknown function.\n\n## Language\n\nen-GB";
    assert_eq!(
        asked["messages"],
        json!([{ "role": "system", "content": prompt }, { "role": "user", "content": told }])
    );
    sidecar.end().await;
    let journal = journal(&home.dir);
    let line = |kind: &str| {
        let kind = format!("\"type\":\"{kind}\"");
        let found = journal.lines().rfind(|line| line.contains(&kind));
        found
            .unwrap_or_else(|| panic!("{kind}: {journal}"))
            .to_owned()
    };
    assert!(
        line("usage").contains("\"purpose\":\"vr_scene\""),
        "{journal}"
    );
    assert!(line("task.budget").contains("\"tokens\":16"), "{journal}");
}

/// Every journal below `folder`.
fn journal(folder: &std::path::Path) -> String {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return String::new();
    };
    let read = |path: std::path::PathBuf| match path.extension() {
        Some(extension) if extension == "jsonl" => {
            std::fs::read_to_string(path).unwrap_or_default()
        }
        _ => journal(&path),
    };
    entries
        .filter_map(|entry| entry.ok())
        .map(|entry| read(entry.path()))
        .collect()
}
