//! The runtime of a folder on another computer: commands travel a workspace socket there and its
//! events come back. A lost socket resumes from the last cursor, so nothing is lost or repeated.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use fl_base::json::{self, JsonObject};
use fl_base::paths::format_cursor;
use fl_base::{Abort, BoxFuture};
use fl_daemon_core::{ProblemCode, RuntimeHandlers, RuntimeProcess, WorkspaceState, refused, wire};
use serde_json::{Value, json};

use crate::connection::Connection;
use crate::pairing::PEER_TIMEOUT;
use crate::proxy::open_peer;
use crate::socket::{Event, Outgoing, PeerSocket};
use crate::util::lock;

mod receive;

const RETRY_MS: [u64; 4] = [500, 1_000, 2_000, 5_000];
const QUEUE: Duration = Duration::from_secs(15);
/// Unlike 1000, this close code leaves an agent at work there; an idle runtime stops by itself.
const LEFT: u16 = 4000;
/// What the peer's daemon says about itself and its own connections stays on the peer.
const PEER_ONLY: [&str; 7] = [
    "stream.hello",
    "stream.error",
    "link.changed",
    "flamewake.changed",
    "flamewake.tell",
    "computers.changed",
    "computers.step",
];

#[derive(Default)]
struct State {
    queue: Vec<(u64, String)>,
    /// The socket in use, open or about to be.
    socket: Option<PeerSocket>,
    /// Commands without an answer yet, by request id, in the order sent.
    sent: Vec<(String, String)>,
    /// The request whose answer proves that everything missed has arrived.
    settling: Option<String>,
    /// True once the current socket has caught up: commands may go straight through.
    live: bool,
    greeted: bool,
    peer: Option<String>,
    after: Option<(String, u64)>,
}

impl State {
    fn write(&mut self, line: &str) {
        if let Some(id) = request_id(line) {
            self.sent.retain(|(known, _)| *known != id);
            self.sent.push((id, line.to_owned()));
        }
        if let Some(socket) = &self.socket {
            socket.send(Outgoing::Text(format!("{{\"command\":{line}}}")));
        }
    }

    fn flow(&mut self) {
        self.live = true;
        for (_, line) in std::mem::take(&mut self.queue) {
            self.write(&line);
        }
    }
}

fn request_id(line: &str) -> Option<String> {
    let value: Value = serde_json::from_str(line).ok()?;
    value["requestId"].as_str().map(str::to_owned)
}

pub(crate) struct ComputerRuntime {
    connection: Arc<Connection>,
    cwd: String,
    projectless: bool,
    handlers: Arc<dyn RuntimeHandlers>,
    stop: Abort,
    state: Mutex<State>,
    next: AtomicU64,
    this: Weak<ComputerRuntime>,
}

pub(crate) fn computer_runtime(
    connection: Arc<Connection>,
    cwd: &str,
    projectless: bool,
    handlers: Arc<dyn RuntimeHandlers>,
) -> Arc<ComputerRuntime> {
    let runtime = Arc::new_cyclic(|this| ComputerRuntime {
        connection,
        cwd: cwd.to_owned(),
        projectless,
        handlers,
        stop: Abort::new(),
        state: Mutex::default(),
        next: AtomicU64::new(0),
        this: this.clone(),
    });
    fl_base::task::spawn("computer runtime", Box::pin(Arc::clone(&runtime).run()));
    runtime
}

impl ComputerRuntime {
    /// Id of the workspace on the other computer, once it was opened there.
    pub(crate) fn peer_id(&self) -> Option<String> {
        lock(&self.state).peer.clone()
    }

    /// A command that could not leave in time fails.
    fn expire(&self, id: u64) {
        let this = self.this.clone();
        let stop = self.stop.clone();
        fl_base::task::spawn(
            "computer command queue",
            Box::pin(async move {
                if stop.sleep(QUEUE).await.is_err() {
                    return;
                }
                let Some(runtime) = this.upgrade() else {
                    return;
                };
                let line = {
                    let mut state = lock(&runtime.state);
                    let at = state.queue.iter().position(|(known, _)| *known == id);
                    at.map(|at| state.queue.remove(at).1)
                };
                if let Some(request) = line.as_deref().and_then(request_id) {
                    let failed = wire::failed_response(&request, "The computer is offline.");
                    runtime.handlers.line(&wire::line(failed));
                }
            }),
        );
    }

    fn finish(&self, code: Option<i32>, signal: Option<&str>) {
        if self.stop.is_aborted() {
            return;
        }
        self.stop.cancel();
        let socket = {
            let mut state = lock(&self.state);
            state.queue.clear();
            state.socket.take()
        };
        if let Some(socket) = socket {
            socket.close(LEFT);
        }
        self.handlers.exit(code, signal);
    }

    /// One socket from open to close; true when it got as far as `stream.hello`.
    async fn stream(&self, path: &str) -> fl_base::Result<bool> {
        let (socket, mut events) = self.connection.socket(path)?;
        lock(&self.state).socket = Some(socket.clone());
        let mut down = self.connection.down.subscribe();
        let mut reached = false;
        let mut opened = false;
        let opening = tokio::time::sleep(PEER_TIMEOUT);
        tokio::pin!(opening);
        loop {
            tokio::select! {
                event = events.recv() => match event {
                    None => break,
                    Some(Event::Open) => opened = true,
                    Some(Event::Text(text)) => {
                        self.receive(&text);
                        reached |= lock(&self.state).live;
                    }
                    Some(Event::Binary(_)) => {}
                },
                () = &mut opening, if !opened => break,
                _ = down.changed() => break,
                _ = self.stop.cancelled() => {
                    // The close frame still has to leave.
                    while events.recv().await.is_some() {}
                    break;
                }
            }
        }
        if !self.stop.is_aborted() {
            socket.terminate();
        }
        let mut state = lock(&self.state);
        state.socket = None;
        state.live = false;
        Ok(reached)
    }

    async fn attach(&self, client: &str) -> fl_base::Result<bool> {
        let info = open_peer(&self.connection, &self.cwd, self.projectless, &self.stop).await?;
        let epoch = self.connection.state().peer_epoch.clone();
        let (epoch, cursor) = {
            let mut state = lock(&self.state);
            state.peer = Some(info.id.clone());
            let cursor = if info.state == WorkspaceState::Starting {
                info.boot_cursor
            } else {
                info.cursor
            };
            state.after.get_or_insert((epoch, cursor)).clone()
        };
        if self.stop.is_aborted() {
            return Ok(false);
        }
        let after = format_cursor(&epoch, cursor);
        let path = format!(
            "/api/workspaces/{}/socket?client={client}&after={after}",
            info.id
        );
        self.stream(&path).await
    }

    async fn run(self: Arc<Self>) {
        let client = format!("pc-{}", fl_base::hash::uuid());
        let mut attempt = 0;
        while !self.stop.is_aborted() {
            let mut generation = self.connection.state().generation;
            let attached = async {
                self.connection.when_online(&self.stop).await?;
                generation = self.connection.state().generation;
                self.attach(&client).await
            };
            match attached.await {
                Ok(true) => attempt = 0,
                Ok(false) => {}
                Err(error) => {
                    if self.stop.is_aborted() {
                        return;
                    }
                    let gone = refused(&error)
                        .is_some_and(|refused| refused.code == ProblemCode::InvalidWorkspace);
                    if gone {
                        let message = wire::line(wire::computer_folder(&error.message));
                        self.handlers.line(&message);
                        return self.finish(None, None);
                    }
                }
            }
            // The computer moved to a better way: go there at once.
            if self.connection.state().generation != generation {
                attempt = 0;
                continue;
            }
            let delay = RETRY_MS[attempt.min(RETRY_MS.len() - 1)];
            attempt += 1;
            let _ = self.stop.sleep(Duration::from_millis(delay)).await;
        }
    }
}

impl RuntimeProcess for ComputerRuntime {
    fn pid(&self) -> u32 {
        std::process::id()
    }

    fn send(&self, line: &str) {
        let mut state = lock(&self.state);
        if state.live && state.socket.is_some() {
            return state.write(line);
        }
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        state.queue.push((id, line.to_owned()));
        drop(state);
        self.expire(id);
    }

    fn stop(&self) -> BoxFuture<'static, ()> {
        let this = self.this.upgrade();
        // The workspace marks itself as stopping only after this call returns.
        let stopped = fl_base::task::spawn(
            "computer runtime stop",
            Box::pin(async move {
                tokio::task::yield_now().await;
                if let Some(runtime) = this {
                    runtime.finish(Some(0), None);
                }
            }),
        );
        Box::pin(async move {
            let _ = stopped.await;
        })
    }
}
