//! What runs on this computer.

use super::*;

impl Presence {
    /// Takes a message of a runtime of this computer.
    pub fn observe(&self, workspace: &Workspace, message: &JsonObject) {
        let Some(kind) = message.get("type").and_then(Value::as_str) else {
            return;
        };
        if INDEX_EVENTS.contains(&kind) {
            self.refresh();
        }
        if ACTIVITY_EVENTS.contains(&kind) {
            self.note(workspace.id(), workspace.cwd(), kind, message);
        }
    }

    pub(super) fn note(&self, id: &str, cwd: &str, kind: &str, message: &JsonObject) {
        let mut state = lock(&self.state);
        let at = state.folders.iter().position(|folder| folder.id == id);
        if kind == "agent.exit" {
            let Some(at) = at else { return };
            state.folders.remove(at);
        } else {
            let at = at.unwrap_or_else(|| {
                state.folders.push(Folder {
                    id: id.to_owned(),
                    cwd: cwd.to_owned(),
                    running: Vec::new(),
                    waits: WorkspaceWaits::default(),
                });
                state.folders.len() - 1
            });
            let folder = &mut state.folders[at];
            let before = folder.running.len();
            let waits_changed = folder.waits.apply(message);
            let session = message.get("sessionId").and_then(Value::as_str);
            if kind == "status" {
                let sessions = message.get("sessions").and_then(Value::as_array);
                let running: Option<Vec<(&str, bool)>> = sessions.and_then(|sessions| {
                    let entry = |entry: &'_ Value| {
                        Some((
                            entry["sessionId"].as_str()?.to_owned(),
                            entry["running"].as_bool()?,
                        ))
                    };
                    let all: Option<Vec<_>> = sessions.iter().map(entry).collect();
                    all.map(|_| {
                        sessions
                            .iter()
                            .map(|entry| {
                                let id = entry["sessionId"].as_str().unwrap_or_default();
                                (id, entry["running"] == true)
                            })
                            .collect()
                    })
                });
                if let Some(running) = running {
                    folder.running = running
                        .into_iter()
                        .filter(|(_, running)| *running)
                        .map(|(id, _)| id.to_owned())
                        .collect();
                }
            } else if let Some(session) = session {
                let failed = kind == "error"
                    && message.get("code").and_then(Value::as_str) == Some("run_failed");
                if kind == "session.started" && !folder.running.iter().any(|id| id == session) {
                    folder.running.push(session.to_owned());
                } else if kind == "session.finished" || failed {
                    folder.running.retain(|id| id != session);
                }
            }
            if !waits_changed && before == folder.running.len() && kind != "status" {
                return;
            }
        }
        if state.clients.is_empty() || state.activity_scheduled {
            return;
        }
        state.activity_scheduled = true;
        let this = self.this.clone();
        fl_base::task::spawn(
            "computer activity",
            Box::pin(async move {
                tokio::time::sleep(ACTIVITY).await;
                if let Some(presence) = this.upgrade() {
                    let mut state = lock(&presence.state);
                    if std::mem::take(&mut state.activity_scheduled) {
                        state.activity();
                    }
                }
            }),
        );
    }
}

impl Presence {
    /// Reads load, addresses and models while some computer is connected.
    pub(super) fn watch(&self) -> LoadWatch {
        let weak = self.this.clone();
        let running = Arc::new(move || weak.upgrade().map_or(0, |presence| presence.running()));
        let weak = self.this.clone();
        let moved = Arc::new(move |load| {
            if let Some(presence) = weak.upgrade() {
                let mut state = lock(&presence.state);
                state.load = frame(&ComputerFrame::Load { load });
                state.broadcast(&state.load);
            }
        });
        let weak = self.this.clone();
        let tick = Arc::new(move || {
            let Some(presence) = weak.upgrade() else {
                return;
            };
            let addresses = presence.addresses();
            {
                let mut state = lock(&presence.state);
                if state.addresses != addresses {
                    state.addresses.clone_from(&addresses);
                    state.broadcast(&frame(&ComputerFrame::Addresses { addresses }));
                }
            }
            fl_base::task::spawn("computer models", presence.tell_models());
        });
        watch_load(running, moved, tick)
    }
}
