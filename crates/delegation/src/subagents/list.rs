//! The subagents of a chat as the `task` tool lists them.

use fl_base::utf16::head;
use serde_json::{Value, json};

use super::state::{Entry, State};

const MAX_SUMMARY: usize = 500;
const MAX_ERROR: usize = 300;

impl State {
    /// Every subagent, oldest first, with long texts cut.
    pub fn list(&self) -> Value {
        self.tasks.values().map(row).collect()
    }
}

fn row(task: &Entry) -> Value {
    let info = &task.info;
    let mut row = json!({
        "id": info.id,
        "callId": info.call_id,
        "name": info.name,
        "avatar": info.avatar,
        "agent": info.agent,
        "prompt": head(&info.prompt, MAX_SUMMARY),
        "state": task.state(),
        "allowPeers": task.letters.peers,
    });
    if let Some(result) = task.life.result.get() {
        row["result"] = json!({"ok": result.ok, "summary": head(&result.summary, MAX_SUMMARY)});
        if let Some(error) = result.error.as_deref().filter(|error| !error.is_empty()) {
            row["result"]["error"] = head(error, MAX_ERROR).into();
        }
    }
    row
}
