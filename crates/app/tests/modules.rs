use fl_modules::read_module;
use serde_json::{Value, json};

use crate::provider::{Provider, Turn, serve};
use crate::support::{CHAT, Home, Sidecar};

/// A project with the module `studio`.
fn home(provider: &Provider) -> Home {
    let home = Home::new(provider);
    let root = home.project.join(".agents/modules/studio");
    let deny = r#"{"decision":"deny","reason":"STUDIO_BLOCKED_READ"}"#;
    // `cmd` of Windows prints the quotes around a text too.
    let block = if cfg!(windows) {
        format!("echo {deny}")
    } else {
        format!("echo '{deny}'")
    };
    let manifest = json!({
        "schemaVersion": 1, "name": "studio", "version": "1.0.0", "description": "Build trailers",
        "capabilities": ["video"], "instructions": ["instructions.md"], "styles": ["theme.css"],
        "resources": [{ "id": "guide", "path": "guide.md", "description": "Trailer guide" }],
        "surfaces": [{ "id": "studio", "title": "Trailer studio", "entry": "surface.html",
            "tools": [], "resources": ["guide"],
            "placement": { "selector": "[data-harness-region=\"shell\"]", "position": "replace" },
            "harness": { "state": true, "events": true, "commands": ["run"] } }],
        "hooks": { "preToolUse": [{ "command": block, "matcher": { "tool": "read" }, "timeoutMs": 5000 }] }
    });
    let files = [
        (".flecten-module/module.json", manifest.to_string()),
        (
            "instructions.md",
            "STUDIO_INSTRUCTIONS: inspect timing.".into(),
        ),
        ("guide.md", "STUDIO_GUIDE: show proof.".into()),
        ("theme.css", ":root{--bg:#182025}".into()),
        ("surface.html", "<h1>Trailer studio</h1>".into()),
    ];
    for (name, text) in files {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    home
}

fn activate() -> Turn {
    Turn::Tool(
        "module",
        json!({ "operation": "activate", "name": "studio" }),
    )
}

async fn state(sidecar: &mut Sidecar) -> Value {
    let list = json!({ "type": "modules.list", "sessionId": CHAT });
    sidecar.get(list).await["moduleState"].clone()
}

async fn develop(home: &Home, sidecar: &mut Sidecar) {
    let path = home.project.join(".agents/modules/studio");
    let revision = read_module(&path).unwrap().revision;
    let trust = json!({ "type": "modules.change", "operation": "trust", "path": path, "revision": revision });
    sidecar.get(trust).await;
    let change = json!({ "type": "modules.change", "operation": "development", "path": path, "enabled": true });
    sidecar.get(change).await;
}

async fn trust(sidecar: &mut Sidecar) -> Value {
    let status = json!({ "type": "status", "sessionId": CHAT });
    sidecar.get(status).await["info"]["trustState"].clone()
}

#[tokio::test]
async fn a_module_works_only_in_a_trusted_project_and_the_decision_lasts() {
    let read = || Turn::Tool("read", json!({ "path": "a.txt" }));
    let turns = vec![
        activate(),
        Turn::Text("<complete>Restricted.</complete>"),
        activate(),
        read(),
        Turn::Text("<complete>Ready.</complete>"),
    ];
    let provider = serve(turns).await;
    let home = home(&provider);
    std::fs::write(home.project.join("a.txt"), "FILE_TEXT").unwrap();
    let mut sidecar = home.start();
    assert_eq!(trust(&mut sidecar).await, "unknown");
    develop(&home, &mut sidecar).await;
    sidecar.get(json!({ "type": "trust.reject" })).await;
    sidecar.run(CHAT, "Use studio").await;
    assert_eq!(state(&mut sidecar).await["active"], json!([]));
    assert!(!provider.last().to_string().contains("STUDIO_INSTRUCTIONS"));
    sidecar.end().await;

    let mut sidecar = home.start();
    assert_eq!(trust(&mut sidecar).await, "untrusted");
    sidecar.get(json!({ "type": "trust.accept" })).await;
    let count = provider.requests.lock().unwrap().len();
    sidecar.run(CHAT, "Use studio now").await;
    let now = state(&mut sidecar).await;
    assert_eq!(now["active"][0]["name"], "studio");
    assert_eq!(
        now["surfaces"],
        json!([]),
        "a page with a place in the window waits to be chosen"
    );
    let requests = provider.requests.lock().unwrap()[count..].to_vec();
    assert!(requests[1].to_string().contains("STUDIO_INSTRUCTIONS"));
    assert!(
        !requests[1].to_string().contains("STUDIO_GUIDE"),
        "a guide is read when it is needed"
    );
    let last = requests[2].to_string();
    assert!(last.contains("STUDIO_BLOCKED_READ") && !last.contains("FILE_TEXT"));
    // What the model has read once stays at the beginning of the next request.
    for pair in requests.windows(2) {
        assert_eq!(pair[0]["tools"], pair[1]["tools"]);
        let (before, after) = (&pair[0]["messages"], &pair[1]["messages"]);
        let before = before.as_array().unwrap();
        assert_eq!(before[..], after.as_array().unwrap()[..before.len()]);
    }
    let other = sidecar
        .get(json!({ "type": "modules.list", "sessionId": "s_other" }))
        .await;
    assert_eq!(other["moduleState"]["active"], json!([]));
    sidecar.end().await;

    let mut sidecar = home.start();
    assert_eq!(trust(&mut sidecar).await, "trusted");
    sidecar.run(CHAT, "Continue").await;
    assert_eq!(state(&mut sidecar).await["active"][0]["name"], "studio");
    sidecar.end().await;
}

#[tokio::test]
async fn the_window_takes_the_look_of_a_chosen_module_before_any_chat() {
    let provider = serve(Vec::new()).await;
    let home = home(&provider);
    let mut sidecar = home.start();
    sidecar.get(json!({ "type": "trust.accept" })).await;
    let root = home.project.join(".agents/modules/studio");
    let revision = read_module(&root).unwrap().revision;
    let change = |operation: &str, more: Value| {
        let mut command = json!({ "type": "modules.change", "operation": operation, "path": root });
        command
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        command
    };
    let of = |kind: &str| json!({ "type": kind, "name": "studio", "surface": "studio", "revision": revision });
    sidecar
        .get(change("trust", json!({ "revision": revision })))
        .await;
    assert_eq!(
        sidecar.ask(of("modules.styles")).await["ok"],
        false,
        "it is not chosen yet"
    );
    let chosen = sidecar
        .get(change("interface", json!({ "enabled": true })))
        .await;
    assert_eq!(chosen["moduleState"]["interfaces"][0]["module"], "studio");
    let styles = sidecar.get(of("modules.styles")).await;
    assert_eq!(styles["moduleStyles"], json!([":root{--bg:#182025}"]));
    let page = sidecar.get(of("modules.surface")).await;
    assert!(
        page["moduleHtml"]
            .as_str()
            .unwrap()
            .contains("Trailer studio")
    );
    let authorize = |command: Value| {
        let mut asked = of("modules.authorize");
        asked["request"] = json!({ "type": "flecten.module.request", "id": "a", "method": "request", "command": command });
        asked
    };
    let granted = sidecar
        .get(authorize(json!({ "type": "run", "prompt": "Task" })))
        .await;
    assert_eq!(granted["moduleAuthorized"], true);
    let refused = sidecar
        .ask(authorize(json!({ "type": "settings.save", "config": {} })))
        .await;
    assert!(
        refused["error"].as_str().unwrap().contains("not granted"),
        "{refused}"
    );
    assert!(provider.requests.lock().unwrap().is_empty());
    sidecar.end().await;
}
