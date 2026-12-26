//! What is kept of one chat, and the incidents it raises.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use fl_base::json::JsonObject;
use fl_base::time;
use fl_ports::OnDrop;
use serde_json::{Value, json};

use super::Observed;

pub(super) const QUIET: Duration = Duration::from_secs(10 * 60);
const WATCHDOG: Duration = Duration::from_secs(90);
const OUTPUT_LINES: usize = 15;

pub(super) type Seen = HashMap<String, (Observed, HashMap<String, Session>)>;

/// One chat of a workspace as far as its messages told.
pub(super) struct Session {
    pub last: Instant,
    pub running: bool,
    pub worker: bool,
    pub task: bool,
    pub pending: HashSet<String>,
    pub reported: HashMap<&'static str, Instant>,
    pub watchdog: HashMap<String, (Instant, String)>,
    pub paths: HashSet<String>,
    /// Plain sentences on the running commands, by call id.
    pub explained: HashMap<String, String>,
    pub output: String,
    pub last_text: String,
    pub lease: Option<OnDrop>,
}

impl Session {
    pub fn new(now: Instant) -> Self {
        Self {
            last: now,
            running: false,
            worker: false,
            task: false,
            pending: HashSet::new(),
            reported: HashMap::new(),
            watchdog: HashMap::new(),
            paths: HashSet::new(),
            explained: HashMap::new(),
            output: String::new(),
            last_text: String::new(),
            lease: None,
        }
    }

    pub fn incident(
        &mut self,
        workspace: &Observed,
        id: &str,
        kind: &'static str,
        detail: &str,
        now: Instant,
    ) -> Option<Value> {
        if self
            .reported
            .get(kind)
            .is_some_and(|at| now.duration_since(*at) < QUIET)
        {
            return None;
        }
        self.reported.insert(kind, now);
        let body = [
            kind.to_owned(),
            detail.to_owned(),
            last_lines(&self.output),
            format!("Changed files: {}", self.paths.len()),
        ];
        let body: Vec<String> = body.into_iter().filter(|part| !part.is_empty()).collect();
        Some(json!({
            "kind": "incident",
            "project": workspace.cwd(),
            "sessionId": id,
            "source": workspace.cwd(),
            "trust": "relay",
            "dedupeKey": format!("{}/{id}/{kind}/{}", workspace.id(), time::now_ms()),
            "body": body.join("\n"),
        }))
    }

    /// Keeps the alerts the runtime still raises, with the time each was first seen.
    pub fn watch(&mut self, alerts: &[Value], now: Instant) {
        let ids: Vec<&str> = alerts
            .iter()
            .filter_map(|a| a["incidentId"].as_str())
            .collect();
        self.watchdog.retain(|key, _| ids.contains(&key.as_str()));
        for alert in alerts {
            let Some(incident) = alert["incidentId"].as_str() else {
                continue;
            };
            let parts = ["kind", "cause", "until"].map(|key| shown(alert.get(key)));
            let parts: Vec<String> = parts.into_iter().filter(|p| !p.is_empty()).collect();
            self.watchdog
                .entry(incident.to_owned())
                .or_insert_with(|| (now, parts.join(" ")));
        }
    }

    /// Remembers what an incident report shows: the last output and the changed files.
    pub fn tool_finished(&mut self, call: &JsonObject, result: &JsonObject, worker: bool) {
        let name = text(call, "name").unwrap_or_default();
        if let Some(call_id) = text(call, "id") {
            self.explained.remove(call_id);
        }
        if matches!(name, "bash" | "terminal")
            && let Some(output) = text(result, "output")
        {
            self.output = last_lines(output);
        }
        let data = inner(result, "data");
        let ok = result.get("ok").and_then(Value::as_bool) == Some(true);
        if let Some(data) = data.filter(|_| ok) {
            if matches!(name, "write" | "edit" | "notebook_edit")
                && let Some(path) = text(data, "path")
            {
                self.paths.insert(path.to_owned());
            }
            if name == "apply_patch"
                && let Some(files) = data.get("files").and_then(Value::as_array)
            {
                let paths = files.iter().filter_map(|file| file["path"].as_str());
                self.paths.extend(paths.map(str::to_owned));
            }
            if worker {
                self.watchdog.clear();
            }
        }
    }
}

/// Incidents of chats that run and say nothing.
pub(super) fn overdue(seen: &mut Seen, now: Instant) -> Vec<Value> {
    let mut events = Vec::new();
    for (workspace, sessions) in seen.values_mut() {
        for (id, session) in sessions.iter_mut() {
            if !(session.running || session.worker) || !session.pending.is_empty() {
                continue;
            }
            if now.duration_since(session.last) >= QUIET {
                let detail = "No activity for ten minutes.";
                events.extend(session.incident(workspace, id, "silent session", detail, now));
            }
            let alerts: Vec<String> = session
                .watchdog
                .values()
                .filter(|(since, _)| now.duration_since(*since) >= WATCHDOG)
                .map(|(_, detail)| detail.clone())
                .collect();
            for detail in alerts {
                events.extend(session.incident(workspace, id, "watchdog", &detail, now));
            }
        }
    }
    events
}

pub(super) fn last_lines(text: &str) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    lines[lines.len().saturating_sub(OUTPUT_LINES)..].join("\n")
}

pub(super) fn text<'a>(value: &'a JsonObject, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

pub(super) fn shown(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) if number.as_f64() != Some(0.0) => number.to_string(),
        _ => String::new(),
    }
}

pub(super) fn inner<'a>(event: &'a JsonObject, key: &str) -> Option<&'a JsonObject> {
    event.get(key).and_then(Value::as_object)
}
