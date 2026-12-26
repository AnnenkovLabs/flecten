//! The `computers.move*` commands: chats on their way from one computer to another.

use std::path::Path;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use fl_base::hash::{hex, random_bytes};
use fl_base::json::JsonObject;
use fl_base::paths::canonical_path;
use fl_base::redact::redact;
use fl_base::time::now_iso;
use fl_base::{Abort, BoxFuture, Result};
use fl_daemon_core::wire;
use fl_move::move_error;
use fl_ports::CommandInput;
use fl_proto_services::computers::ComputerStatus;
use fl_proto_services::moves::{Move, MoveEnd, MoveErrorCode, MoveLook, MovePhase, MoveState};
use serde_json::{Value, json};
use tokio::task::JoinHandle;

use crate::commands::{computer, invalid, optional, required};
use crate::computers::Hub;
use crate::connection::Connection;
use crate::move_host::{ASK, Folder, MoveHost, Peers, ask};
use crate::move_run::MoveRun;
use crate::move_store::{Journal, MoveStore, Scratch};
use crate::util::{computer_name, lock};

mod commands;

const EVENT: Duration = Duration::from_millis(200);

impl Peers for Hub {
    fn connection(&self, location: &str) -> Option<Arc<Connection>> {
        Hub::connection(self, location)
    }

    fn request(
        &self,
        location: Option<&str>,
        folder: &Folder,
        mut command: Value,
        limit: Duration,
    ) -> BoxFuture<'static, Result<String>> {
        let mut open = json!({ "cwd": folder.cwd, "projectless": folder.projectless });
        if let Some(location) = location {
            open["location"] = location.into();
        }
        command["requestId"] = fl_base::hash::uuid().into();
        let asked = || -> Result<_> {
            let workspace = (self.options.registry)()?.open(open)?;
            let command = CommandInput::parse(command)?;
            Ok(workspace.request(command, limit, None))
        };
        match asked() {
            Ok(reply) => reply,
            Err(error) => Box::pin(std::future::ready(Err(error))),
        }
    }
}

#[derive(Default)]
struct State {
    runs: Vec<Arc<MoveRun>>,
    tasks: Vec<JoinHandle<()>>,
    /// Chats whose move is being prepared.
    starting: Vec<String>,
    loaded: Option<tokio::sync::watch::Receiver<bool>>,
    event: bool,
}

pub(crate) struct Moves {
    hub: Arc<Hub>,
    host: Arc<MoveHost>,
    state: Mutex<State>,
}

/// Takes a chat back from the list of those being prepared.
struct Starting<'a>(&'a Moves, &'a str);

impl Drop for Starting<'_> {
    fn drop(&mut self) {
        lock(&self.0.state).starting.retain(|chat| chat != self.1);
    }
}

impl Moves {
    pub(crate) fn new(hub: Arc<Hub>) -> Arc<Self> {
        Arc::new_cyclic(|this: &Weak<Self>| {
            let (changed, refresh) = (this.clone(), Arc::clone(&hub));
            let host = MoveHost {
                profile: hub.options.profile.clone(),
                stop: Abort::new(),
                peers: Arc::clone(&hub) as Arc<dyn Peers>,
                store: MoveStore::new(&hub.options.profile, Arc::clone(&hub.options.log)),
                changed: Box::new(move || {
                    if let Some(moves) = changed.upgrade() {
                        moves.changed();
                    }
                }),
                refresh: Box::new(move || (refresh.options.refresh)()),
            };
            Self {
                hub: Arc::clone(&hub),
                host: Arc::new(host),
                state: Mutex::default(),
            }
        })
    }

    /// Goes on with what an earlier daemon left unfinished.
    pub(crate) fn start(self: &Arc<Self>) {
        let mut state = lock(&self.state);
        if state.loaded.is_some() {
            return;
        }
        let (done, loaded) = tokio::sync::watch::channel(false);
        state.loaded = Some(loaded);
        let this = Arc::clone(self);
        fl_base::task::spawn(
            "moves load",
            Box::pin(async move {
                for journal in this.host.store.load().await {
                    // A move asked for while these were being read is already under way.
                    let known = lock(&this.state)
                        .runs
                        .iter()
                        .any(|run| run.journal().mv.id == journal.mv.id);
                    if !known {
                        this.run(journal);
                    }
                }
                done.send_replace(true);
            }),
        );
    }

    async fn loaded(&self) {
        let loaded = lock(&self.state).loaded.clone();
        if let Some(mut loaded) = loaded {
            let _ = loaded.wait_for(|done| *done).await;
        }
    }

    /// Ends the work before the runtimes close; the journals stay as they are.
    pub(crate) fn halt(&self) {
        self.host.stop.cancel();
    }

    pub(crate) async fn stop(&self) {
        self.halt();
        self.loaded().await;
        let tasks = std::mem::take(&mut lock(&self.state).tasks);
        for task in tasks {
            let _ = task.await;
        }
    }

    pub(crate) fn removed(&self, location: &str) {
        let runs = lock(&self.state).runs.clone();
        runs.iter().for_each(|run| run.removed(location));
    }

    fn run(&self, journal: Journal) {
        if self.host.stop.is_aborted() {
            return;
        }
        let id = journal.mv.id.clone();
        let run = MoveRun::new(Arc::clone(&self.host), journal);
        let hub = Arc::clone(&self.hub);
        let stop = self.host.stop.clone();
        let work = Arc::clone(&run).run();
        let task = fl_base::task::spawn(
            "move",
            Box::pin(async move {
                if let Err(error) = work.await
                    && !stop.is_aborted()
                {
                    let error = redact(&error.message);
                    hub.log(&format!("computers: move {id}: {error}"));
                }
            }),
        );
        let mut state = lock(&self.state);
        state.runs.push(run);
        state.tasks.retain(|task| !task.is_finished());
        state.tasks.push(task);
    }

    fn list(&self) -> Vec<Move> {
        let runs = lock(&self.state).runs.clone();
        let mut moves: Vec<Move> = runs
            .iter()
            .filter_map(|run| {
                let journal = run.journal();
                (!journal.old()).then(|| journal.mv.clone())
            })
            .collect();
        moves.sort_by(|left, right| left.started_at.cmp(&right.started_at));
        moves
    }

    fn changed(self: &Arc<Self>) {
        if self.host.stop.is_aborted() || std::mem::replace(&mut lock(&self.state).event, true) {
            return;
        }
        let this = Arc::clone(self);
        fl_base::task::spawn(
            "moves changed",
            Box::pin(async move {
                if this.host.stop.sleep(EVENT).await.is_err() {
                    return;
                }
                lock(&this.state).event = false;
                (this.hub.options.announce)(wire::moves_changed(&this.list()));
            }),
        );
    }
}
