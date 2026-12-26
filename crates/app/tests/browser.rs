//! The agent browser of a project that nobody opened yet.

use serde_json::{Value, json};

use crate::provider::{Turn, serve};
use crate::support::{CHAT, Home};

/// Programs that `parent` started.
#[cfg(target_os = "linux")]
fn children(parent: u32) -> Vec<String> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir("/proc").unwrap().flatten() {
        let status = std::fs::read_to_string(entry.path().join("status")).unwrap_or_default();
        if status.contains(&format!("\nPPid:\t{parent}\n")) {
            let line = std::fs::read(entry.path().join("cmdline")).unwrap_or_default();
            found.push(String::from_utf8_lossy(&line).replace('\0', " "));
        }
    }
    found
}

#[tokio::test]
async fn a_chat_knows_of_the_browser_and_starts_none() {
    let provider = serve(vec![Turn::Text("Hello."), Turn::Text("none")]).await;
    let home = Home::new(&provider);
    let mut sidecar = home.start();
    sidecar.run(CHAT, "Hi").await;
    let first = provider.requests.lock().unwrap()[0].clone();
    let tools = first["tools"].as_array().unwrap();
    let names = tools.iter().filter_map(|tool| {
        let name = tool["function"]["name"].as_str()?;
        name.starts_with("browser_").then_some(name)
    });
    // The others come when it opens a browser, and `tool_search` says nothing of them.
    assert_eq!(names.collect::<Vec<_>>(), ["browser_open"]);
    assert!(!first.to_string().contains("browser_login"));

    let command = |action: &str| json!({ "type": "browser", "action": action, "sessionId": CHAT });
    let state = sidecar.get(command("state")).await;
    assert_eq!(
        state["browser"],
        json!({ "state": null, "offerImport": true })
    );
    let mut quiet = command("unwatch");
    quiet["noReply"] = true.into();
    sidecar.send(quiet).await;
    let library = json!({ "type": "browser.library", "action": "privacy.get" });
    let library = sidecar.get(library).await;
    assert_eq!(library["library"]["privacy"]["historyDays"], 90);
    let wrong: Value = sidecar.ask(command("fly")).await;
    assert_eq!(wrong["ok"], false);
    #[cfg(target_os = "linux")]
    assert_eq!(children(sidecar.child.id().unwrap()), [""; 0]);
    sidecar.end().await;
}
