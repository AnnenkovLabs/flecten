//! What goes between this computer and the ones with led chats: commands there, and here the wake
//! of a leader when a computer tells something new. Nothing is polled.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use fl_base::hash::sha256_hex;
use fl_base::json::JsonObject;
use fl_base::markdown::markdown_value;
use fl_base::redact::redact;
use fl_base::{BoxFuture, Error, Result};
use fl_ports::SANDBOX_WAIT;
use fl_proto_services::chats::LedNews;
use fl_proto_services::server::ProjectLocation;
use serde_json::{Value, json};

use crate::connection::Call;
use crate::led::Led;
use crate::led_wire::{Ending, LedEntry, makes_sandbox};
use crate::move_host::{Folder, ask};
use crate::util::{computer_name, lock};

mod wake;

const COMMAND: Duration = Duration::from_secs(11 * 60);
const PEER: Duration = Duration::from_secs(60);
const WAKE: Duration = Duration::from_secs(60);
const RUN_ENDS: [&str; 3] = ["session.finished", "session.state", "job.finished"];

impl Led {
    /// Something about some computer changed: the ones that look different are asked for news.
    pub(crate) fn changed(&self) {
        let computers: HashSet<String> = self
            .store
            .chats()
            .into_iter()
            .map(|entry| entry.computer)
            .collect();
        for id in computers {
            let now = match self.hub.connection(&id) {
                Some(connection) => {
                    let computer = connection.computer();
                    format!(
                        "{:?}:{}:{}",
                        computer.status, computer.revision, computer.activity_revision
                    )
                }
                None => "gone".to_owned(),
            };
            let known = lock(&self.deliveries).seen.insert(id.clone(), now.clone());
            if known.as_ref() != Some(&now) {
                self.schedule(&id);
            }
        }
    }

    /// A run of a leader here ended, so news that found it busy is offered again.
    pub(crate) fn observe(&self, message: &JsonObject) {
        let kind = message.get("type").and_then(Value::as_str);
        let Some(session) = message.get("sessionId").and_then(Value::as_str) else {
            return;
        };
        if !kind.is_some_and(|kind| RUN_ENDS.contains(&kind)) {
            return;
        }
        let computer = lock(&self.deliveries).waiting.get(session).cloned();
        if let Some(computer) = computer {
            self.schedule(&computer);
        }
    }

    /// The leading chat is gone: nothing waits for it.
    pub(crate) fn forget(&self, leader: &str) {
        lock(&self.deliveries).waiting.remove(leader);
    }

    pub(crate) fn command(
        &self,
        computer: &str,
        cwd: &str,
        command: Value,
    ) -> BoxFuture<'static, Result<Value>> {
        if let Err(error) = self.online(computer) {
            return Box::pin(std::future::ready(Err(error)));
        }
        let limit = if makes_sandbox(&command) {
            SANDBOX_WAIT + Duration::from_secs(60)
        } else {
            COMMAND
        };
        let folder = Folder {
            cwd: cwd.to_owned(),
            projectless: false,
        };
        let peers = self.hub.as_ref();
        ask(peers, Some(computer), &folder, command, limit, &self.stop)
    }

    /// The move routes of another computer, which also take the code of led chats.
    pub(crate) async fn peer(
        &self,
        id: &str,
        method: reqwest::Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value> {
        let mut call = Call::new(method, format!("/api/computer/moves/{path}"))
            .until(self.stop.with_timeout(PEER));
        if let Some(body) = body {
            call = call.json(&body);
        }
        let reply = self.online(id)?.call(call).await?;
        if !reply.ok() {
            return Err(Error::internal(format!(
                "The computer answered {}.",
                reply.status()
            )));
        }
        reply.json().await
    }

    /// Asks again although nothing seems to have changed.
    pub(crate) fn schedule(&self, computer: &str) {
        // A run that has not started yet sees the newest state anyway.
        if lock(&self.deliveries).queued.contains(computer) || self.stop.is_aborted() {
            return;
        }
        drop(self.run(computer));
    }

    /// One delivery at a time for each computer.
    pub(crate) fn run(&self, computer: &str) -> BoxFuture<'static, ()> {
        let Some(this) = self.this.upgrade() else {
            return Box::pin(std::future::ready(()));
        };
        let computer = computer.to_owned();
        let queue = {
            let mut deliveries = lock(&self.deliveries);
            deliveries.queued.insert(computer.clone());
            Arc::clone(deliveries.queues.entry(computer.clone()).or_default())
        };
        let turn = queue.turn(&self.stop);
        let (done, finished) = tokio::sync::oneshot::channel();
        let task = fl_base::task::spawn(
            "led delivery",
            Box::pin(async move {
                if let Ok(_turn) = turn.await {
                    lock(&this.deliveries).queued.remove(&computer);
                    let result = this.deliver(&computer).await;
                    this.report(&computer, result);
                }
                let _ = done.send(());
            }),
        );
        {
            let mut deliveries = lock(&self.deliveries);
            deliveries.tasks.retain(|task| !task.is_finished());
            deliveries.tasks.push(task);
        }
        Box::pin(async move {
            let _ = finished.await;
        })
    }

    /// Logs a failure; what failed is tried again at the next change and holds back nothing else.
    fn report(&self, computer: &str, result: Result<()>) {
        if let Err(error) = result
            && !self.stop.is_aborted()
        {
            let error = redact(&error.message);
            self.hub.log(&format!("led: {computer}: {error}"));
        }
    }

    fn chats_of(&self, computer: &str) -> Vec<LedEntry> {
        let mut chats = self.store.chats();
        chats.retain(|entry| entry.computer == computer);
        chats
    }

    async fn deliver(&self, computer: &str) -> Result<()> {
        if self.hub.connection(computer).is_none() {
            return self.removed(self.chats_of(computer)).await;
        }
        if self.online(computer).is_err() {
            return Ok(());
        }
        for entry in self.chats_of(computer) {
            if entry.end.is_some() {
                let ended = self.end(&entry).await;
                self.report(computer, ended);
            }
        }
        let mut groups: Vec<LedEntry> = Vec::new();
        for entry in self.chats_of(computer) {
            if entry.end.is_none() {
                groups.retain(|known| known.leader != entry.leader || known.cwd != entry.cwd);
                groups.push(entry);
            }
        }
        for entry in groups {
            let told = self.news(&entry).await;
            self.report(computer, told);
        }
        Ok(())
    }

    /// A stop, or the removal of a chat whose start failed, that was not there yet.
    async fn end(&self, entry: &LedEntry) -> Result<()> {
        let (computer, chat) = (entry.computer.as_str(), entry.chat.as_str());
        let drop = entry.end == Some(Ending::Drop);
        let mut command = json!({
            "type": "chats.led",
            "leader": { "id": entry.leader, "title": "", "computer": computer_name() },
            "args": { "operation": "stop", "id": chat },
            "drop": drop,
        });
        if drop
            && entry.made.is_some()
            && let Some(base) = &entry.base
        {
            command["unland"] = base.as_str().into();
        }
        self.command(computer, &entry.cwd, command).await?;
        if !drop {
            // A drop asked for meanwhile stays.
            let patched = self
                .store
                .patch(chat, |known| {
                    if known.end == Some(Ending::Stop) {
                        known.end = None;
                    }
                })
                .await;
            self.report(computer, patched);
            return Ok(());
        }
        if let Some(made) = &entry.made {
            let registry = (self.hub.options.registry)()?;
            let location = ProjectLocation::Computer(computer.to_owned());
            let open = registry
                .list()
                .into_iter()
                .find(|known| known.location.as_ref() == Some(&location) && known.cwd == entry.cwd);
            if let Some(open) = open {
                registry.close(&open.id, true).await?;
            }
            // Removes the folder made for the chat, unless something is in it.
            let path = format!("{made}?failed=1");
            let delete = reqwest::Method::DELETE;
            self.peer(computer, delete, &path, None).await?;
        }
        let removed = self.store.remove(|known| known.chat == chat).await;
        self.report(computer, removed);
        if entry.made.is_some() {
            let forgot = self
                .store
                .forget_folder(computer, &entry.leader_cwd, &entry.cwd)
                .await;
            self.report(computer, forgot);
        }
        Ok(())
    }
}
