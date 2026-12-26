use fl_base::time;
use fl_ports::{DaemonEndpoint, LinesModule, ModuleDaemon};
use serde_json::json;

use crate::support::{Stage, call, lock, row, until};

/// Says what it got into `heard.jsonl` beside itself.
const PLUGIN: &str = r#"
import { appendFileSync } from "node:fs";
import { createInterface } from "node:readline";
const tell = (message) => process.stdout.write(JSON.stringify(message) + "\n");
createInterface({ input: process.stdin }).on("line", (line) => {
  appendFileSync("heard.jsonl", line + "\n");
  if (JSON.parse(line).type !== "start") return;
  tell({ type: "inbound", channel: "unknown", text: "Dropped", from: "x" });
  tell({ type: "inbound", channel: "chat", text: "Is it done?", from: "x", reactTo: "m1" });
  tell({ type: "event", event: "mail", data: { subject: "Invoice", tags: ["a", "b"] } });
});
"#;

fn module() -> LinesModule {
    let endpoint = |id: &str, title: &str| DaemonEndpoint {
        id: id.to_owned(),
        title: title.to_owned(),
    };
    LinesModule {
        name: "post".to_owned(),
        revision: "one".to_owned(),
        enabled: true,
        trusted: true,
        daemon: Some(ModuleDaemon {
            entry: "plugin.mjs".to_owned(),
            channels: vec![endpoint("chat", "Post chat")],
            events: vec![endpoint("mail", "New mail")],
        }),
    }
}

#[tokio::test]
async fn a_plugin_brings_messages_and_events_and_carries_the_answer() {
    let answer = json!({ "text": "Yes, **done**", "threads": [], "done": true });
    let stage = Stage::idle(vec![call("answer", "say", answer)], &[]);
    let folder = stage.modules.root.join("post");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("plugin.mjs"), PLUGIN).unwrap();
    // The first copy of the module fails, which must not end the plugin.
    *lock(&stage.modules.refuse) = 1;
    *lock(&stage.modules.list) = vec![module()];
    // A paused watch still listens, so nobody is woken for the event.
    let watch = json!([{
        "id": "mail", "title": "Mail", "instruction": "Read it", "news": "Invoices",
        "enabled": false, "when": { "event": "plugin:post/mail" }, "createdAt": time::now_iso(),
    }]);
    let kept = stage.profile.join("lines/lines");
    std::fs::create_dir_all(&kept).unwrap();
    std::fs::write(kept.join("watches.json"), watch.to_string()).unwrap();
    stage.home.init().await.unwrap();
    let line = stage.line();
    let heard = || std::fs::read_to_string(folder.join("heard.jsonl")).unwrap_or_default();
    until("the answer", || heard().lines().count() == 2).await;
    let heard = heard();
    let sent = json!({
        "type": "send", "channel": "chat", "text": "Yes, done", "markdown": "Yes, **done**",
    });
    assert_eq!(
        heard,
        format!("{}\n{sent}\n", r#"{"type":"start","config":{}}"#)
    );
    let message = row(&line, |row| row.origin.is_some()).unwrap();
    assert_eq!(message.text.as_deref(), Some("Is it done?"));
    assert_eq!(message.channel.as_deref(), Some("post/chat"));
    assert_eq!(message.origin.unwrap().react_to.as_deref(), Some("m1"));
    assert!(stage.seen().contains("Post chat"));
    assert_eq!(stage.model.requests().len(), 1);
    let plugins = stage.home.state().unwrap()["plugins"].clone();
    let shown = json!([{
        "module": "post", "channels": ["chat"], "events": ["mail"], "status": "running",
    }]);
    assert_eq!(plugins, shown);

    // The schedule notices within a minute that the module is gone.
    lock(&stage.modules.list).clear();
    stage.home.start();
    stage.minute().await;
    until("the end", || {
        stage.home.state().unwrap()["plugins"] == json!([])
    })
    .await;
    stage.end().await;
}
