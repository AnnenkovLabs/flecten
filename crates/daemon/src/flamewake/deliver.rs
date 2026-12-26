//! Handing `text` to the line or the project of a name.

use std::collections::HashSet;
use std::sync::Arc;

use fl_base::{hash, task};
use fl_daemon_core::WorkspaceState;
use fl_proto_services::flamewake::FlamewakeDaemonAsk;
use serde_json::json;

use super::follow::{accepted, command};
use super::pass::{LIMIT, Pass, Run};

impl Pass {
    /// Hands `text` to the line or project named `to`, and answers the engine.
    pub fn accept(&self, id: String, to: String, text: String) {
        let Some(this) = self.this.upgrade() else {
            return;
        };
        task::spawn(
            "flamewake pass",
            Box::pin(async move {
                let line = this.lock().names.get(&to).cloned();
                let outcome = match line {
                    Some(line) => this.to_line(line, text).await,
                    None => this.to_project(to, text).await,
                };
                let (ok, message, news) = match outcome {
                    Ok(news) => (true, String::new(), news),
                    Err(why) => (false, why.to_owned(), None),
                };
                (this.send)(FlamewakeDaemonAsk::Passed {
                    id,
                    ok,
                    text: message,
                });
                if let Some((from, news)) = news {
                    for text in news {
                        (this.send)(FlamewakeDaemonAsk::Told {
                            from: from.clone(),
                            text,
                        });
                    }
                }
            }),
        );
    }

    async fn to_line(
        &self,
        line_id: String,
        text: String,
    ) -> Result<Option<(String, Vec<String>)>, &'static str> {
        const OFFLINE: &str = "Lines is offline.";
        let home = self
            .lines
            .home()
            .filter(|home| home.info().state != WorkspaceState::Stopped)
            .ok_or(OFFLINE)?;
        let fields = json!({
            "lineId": line_id,
            "text": text,
            "context": [],
            "origin": { "device": "desktop", "input": "voice" },
        });
        let command = command("lines.send", fields);
        let reply = home.request(command, LIMIT, None).await;
        match reply.ok().and_then(|line| accepted(&line)) {
            Some(true) => Ok(None),
            Some(false) => Err("The line could not take this message."),
            None => Err(OFFLINE),
        }
    }

    async fn to_project(
        &self,
        to: String,
        text: String,
    ) -> Result<Option<(String, Vec<String>)>, &'static str> {
        const REFUSED: &str = "The project could not start the task.";
        let cwd = self.lock().projects.get(&to).cloned();
        let cwd = cwd.ok_or("No line or project has that name.")?;
        let session = format!("s_{}", hash::uuid());
        let workspace = self
            .registry
            .open(json!({ "cwd": cwd }))
            .map_err(|_| REFUSED)?;
        let run = Run {
            _lease: workspace.retain_task(),
            workspace: Arc::clone(&workspace),
            requests: HashSet::new(),
            message: String::new(),
            worker: false,
            pending: Some(Vec::new()),
            over: false,
            from: to.clone(),
        };
        self.lock().runs.insert(session.clone(), run);
        let command = command("run", json!({ "sessionId": session, "prompt": text }));
        let reply = workspace.request(command, LIMIT, None).await;
        if reply.ok().and_then(|line| accepted(&line)) != Some(true) {
            self.lock().runs.remove(&session);
            return Err(REFUSED);
        }
        let (news, ended) = {
            let mut state = self.lock();
            let run = state.runs.get_mut(&session);
            let news = run.and_then(|run| run.pending.take());
            let over = state.runs.get(&session).is_some_and(|run| run.over);
            (news, over.then(|| state.runs.remove(&session)).flatten())
        };
        drop(ended);
        Ok(news.map(|news| (to, news)))
    }
}
