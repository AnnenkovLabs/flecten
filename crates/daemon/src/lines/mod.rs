//! Follows the tasks of the workspaces and tells the home of Lines what happens to them.

mod events;
mod home;
mod report;
mod session;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use fl_app::daemon::line_templates;
use fl_base::json::JsonObject;
use fl_base::{BoxFuture, task};
use fl_daemon_core::{LinesWorkspace, Workspace};
use fl_ports::{CommandInput, OnDrop, Subscription};
use serde_json::{Value, json};
use tokio::task::JoinHandle;

use self::session::Session;
pub use home::{Observed, lines_home};

const TICK: Duration = Duration::from_secs(10);

/// Takes the events instead of the home of this computer.
pub(crate) type Sink = Arc<dyn Fn(Value) + Send + Sync>;
/// Opens the home of a profile that has none yet.
pub(crate) type Wake = Arc<dyn Fn() -> BoxFuture<'static, Option<Arc<Workspace>>> + Send + Sync>;
type Listener = Arc<dyn Fn(&JsonObject) + Send + Sync>;

#[derive(Default)]
struct State {
    home: Option<Arc<Workspace>>,
    sink: Option<Sink>,
    wake: Option<Wake>,
    on_home: Option<Arc<dyn Fn() + Send + Sync>>,
    listeners: Vec<(u64, Listener)>,
    next: u64,
    seen: HashMap<String, (Observed, HashMap<String, Session>)>,
    /// `project/sessionId` of the tasks the lines own.
    owners: HashSet<String>,
    timer: Option<JoinHandle<()>>,
}

/// The daemon's view of Lines: its home and what happened in the other workspaces.
#[derive(Default)]
pub struct LinesObserver {
    state: Mutex<State>,
}

impl LinesObserver {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn home(&self) -> Option<Arc<Workspace>> {
        self.lock().home.clone()
    }

    /// Takes `home` as the workspace of Lines. Needs a tokio runtime.
    pub(crate) fn start(self: &Arc<Self>, home: Arc<Workspace>) {
        let this = Arc::downgrade(self);
        let timer = task::spawn(
            "lines watch",
            Box::pin(async move {
                loop {
                    tokio::time::sleep(TICK).await;
                    let Some(this) = this.upgrade() else { return };
                    this.check(Instant::now());
                }
            }),
        );
        let previous = {
            let mut state = self.lock();
            state.home = Some(home);
            state.timer.replace(timer)
        };
        if let Some(previous) = previous {
            previous.abort();
        }
        self.home_changed();
    }

    pub(crate) fn stop(&self) {
        {
            let mut state = self.lock();
            if let Some(timer) = state.timer.take() {
                timer.abort();
            }
            state.home = None;
        }
        self.home_changed();
    }

    fn home_changed(&self) {
        let on_home = self.lock().on_home.clone();
        if let Some(on_home) = on_home {
            on_home();
        }
    }

    pub(crate) fn set_on_home(&self, on_home: Option<Arc<dyn Fn() + Send + Sync>>) {
        self.lock().on_home = on_home;
    }

    pub(crate) fn set_sink(&self, sink: Option<Sink>) {
        self.lock().sink = sink;
    }

    pub(crate) fn set_wake(&self, wake: Wake) {
        self.lock().wake = Some(wake);
    }

    /// Sends an event to Lines, wherever it lives.
    pub(crate) fn send(&self, event: Value) {
        let (sink, home) = {
            let state = self.lock();
            (state.sink.clone(), state.home.clone())
        };
        if let Some(sink) = sink {
            return sink(event);
        }
        let (Some(home), Value::Object(fields)) = (home, event) else {
            return;
        };
        home.command(CommandInput::new("lines.event", fields), "daemon", None);
    }

    fn check(&self, now: Instant) {
        let events = session::overdue(&mut self.lock().seen, now);
        for event in events {
            self.send(event);
        }
    }

    /// One message of a workspace, before the clients see it.
    pub(crate) fn observe(&self, workspace: &Observed, raw: &JsonObject) {
        let Some(home) = self.home() else { return };
        if workspace.is(&home) {
            if raw.get("type") == Some(&json!("lines.changed")) {
                self.changed(raw);
            }
            return;
        }
        let outcome = {
            let mut state = self.lock();
            let State { seen, owners, .. } = &mut *state;
            events::observe(seen, owners, workspace, raw, Instant::now())
        };
        // Leases end outside the lock: the workspace may stop its runtime at once.
        drop(outcome.released);
        for event in outcome.events {
            self.send(event);
        }
    }

    fn changed(&self, raw: &JsonObject) {
        let listeners: Vec<Listener> = {
            let mut state = self.lock();
            state.owners = owners(raw.get("state"));
            state.listeners.iter().map(|(_, l)| Arc::clone(l)).collect()
        };
        for listener in listeners {
            listener(raw);
        }
    }
}

fn owners(state: Option<&Value>) -> HashSet<String> {
    let list = |value: Option<&Value>| value.and_then(Value::as_array).cloned().unwrap_or_default();
    let mut owners = HashSet::new();
    for line in list(state.and_then(|state| state.get("lines"))) {
        for task in list(line.get("tasks")) {
            if let (Some(project), Some(session)) =
                (task["project"].as_str(), task["sessionId"].as_str())
            {
                owners.insert(format!("{project}/{session}"));
            }
        }
    }
    owners
}

/// The observer as the sockets of the other workspaces reach the home.
pub(crate) struct Gateway(pub Arc<LinesObserver>);

impl LinesWorkspace for Gateway {
    fn current(&self) -> Option<Arc<Workspace>> {
        self.0.home()
    }

    fn can_wake(&self) -> bool {
        self.0.lock().wake.is_some()
    }

    fn wake(&self) -> BoxFuture<'static, Option<Arc<Workspace>>> {
        let wake = self.0.lock().wake.clone();
        Box::pin(async move {
            match wake {
                Some(wake) => wake().await,
                None => None,
            }
        })
    }

    fn listen(&self, listener: Arc<dyn Fn(&JsonObject) + Send + Sync>) -> Subscription {
        let id = {
            let mut state = self.0.lock();
            state.next += 1;
            let id = state.next;
            state.listeners.push((id, listener));
            id
        };
        let observer = Arc::clone(&self.0);
        OnDrop::new(Box::new(move || {
            observer.lock().listeners.retain(|(at, _)| *at != id);
        }))
    }

    fn templates(&self) -> Vec<Value> {
        line_templates()
    }
}
