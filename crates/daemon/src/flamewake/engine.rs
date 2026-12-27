//! The engine process: starting it, restarting it and passing what it says on.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use fl_base::Result;
use fl_base::redact::SecretGuard;
use fl_daemon_core::{Log, ProblemCode, RestartPolicy, WorkspaceRegistry, refuse, wire};
use fl_proto_services::flamewake::{
    FlamewakeAsk, FlamewakeDaemonAsk, FlamewakeRunStatus, FlamewakeStatus,
};
use serde::Serialize;
use serde_json::Value;
use tokio::sync::{mpsc, watch};

use super::history::History;
use super::models::Models;
use super::pass::Pass;
use super::process::binary;
use super::routes::DesktopTasks;
use crate::lines::LinesObserver;

pub(super) const KEY: &str = "FIREWORKS_API_KEY";
const QUIT_WAIT: Duration = Duration::from_secs(5);

pub(crate) struct FlamewakeOptions {
    pub profile: PathBuf,
    /// A server has no desktop to work on.
    pub server: bool,
    pub env: HashMap<OsString, OsString>,
    pub log: Log,
    pub registry: Arc<WorkspaceRegistry>,
    pub lines: Arc<LinesObserver>,
}

pub(super) struct Child {
    pub input: mpsc::UnboundedSender<String>,
    pub kill: Arc<tokio::sync::Notify>,
    pub finished: watch::Receiver<bool>,
}

pub(super) struct Inner {
    pub status: FlamewakeStatus,
    pub history: History,
    pub child: Option<Child>,
    pub enabled: bool,
    /// The engine has a model to think with.
    pub set_up: bool,
    pub restarts: RestartPolicy,
    pub needs: String,
    /// A key that replaces a saved one once the engine says that it works.
    pub new_key: Option<String>,
    /// The streams whose page is in front of the person.
    pub homes: HashSet<usize>,
    pub secrets: Vec<(String, SecretGuard)>,
}

pub(crate) struct Flamewake {
    pub(super) options: FlamewakeOptions,
    pub(super) path: Option<PathBuf>,
    pub(super) settings: PathBuf,
    pub(super) inner: Mutex<Inner>,
    /// Commands and restarts change the engine one at a time.
    pub(super) changes: tokio::sync::Mutex<()>,
    pub(crate) pass: Arc<Pass>,
    pub(super) models: Arc<Models>,
    pub(super) tasks: DesktopTasks,
    pub(super) this: Weak<Flamewake>,
}

impl Flamewake {
    pub fn new(options: FlamewakeOptions) -> Arc<Self> {
        let path = binary(&options);
        let settings = options.profile.join("flamewake.json");
        let status = FlamewakeStatus {
            status: match path {
                Some(_) => FlamewakeRunStatus::Off,
                None => FlamewakeRunStatus::Missing,
            },
            error: None,
        };
        let runtime = tokio::runtime::Handle::current();
        Arc::new_cyclic(|this: &Weak<Self>| {
            let engine = this.clone();
            let send: Arc<dyn Fn(FlamewakeDaemonAsk) + Send + Sync> = Arc::new(move |ask| {
                if let Some(engine) = engine.upgrade() {
                    engine.tell_engine(&ask);
                }
            });
            let pass = Pass::new(
                options.profile.clone(),
                Arc::clone(&options.registry),
                Arc::clone(&options.lines),
                Arc::clone(&send),
            );
            Self {
                models: Models::new(options.profile.clone(), &options.env, send),
                tasks: DesktopTasks::default(),
                pass,
                path,
                settings,
                inner: Mutex::new(Inner {
                    status,
                    history: History::default(),
                    child: None,
                    enabled: false,
                    set_up: false,
                    restarts: RestartPolicy::new(runtime),
                    needs: String::new(),
                    new_key: None,
                    homes: HashSet::new(),
                    secrets: Vec::new(),
                }),
                changes: tokio::sync::Mutex::new(()),
                this: this.clone(),
                options,
            }
        })
    }

    pub(super) fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn log(&self, line: &str) {
        (self.options.log)(&format!("[flamewake] {line}"));
    }

    /// Turns the engine on again if the profile had it on.
    pub async fn start(&self) {
        if self.path.is_none() || !self.settings.exists() {
            return;
        }
        // A damaged file must not keep the whole daemon from starting.
        let saved = std::fs::read(&self.settings)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .and_then(|value| value.get("enabled")?.as_bool());
        match saved {
            None => self.log("flamewake.json is damaged; it stays off."),
            Some(false) => {}
            Some(true) => {
                let _change = self.changes.lock().await;
                self.enable(true).await;
            }
        }
    }

    pub async fn stop(&self) {
        let _change = self.changes.lock().await;
        self.enable(false).await;
        self.lock().secrets.clear();
    }

    pub(super) fn change(&self, status: FlamewakeRunStatus, error: Option<String>) {
        let next = FlamewakeStatus { status, error };
        {
            let mut inner = self.lock();
            if inner.status == next {
                return;
            }
            inner.status = next.clone();
        }
        let message = wire::flamewake_changed(&next);
        self.options.registry.announce(&message);
    }

    pub(super) async fn enable(&self, on: bool) {
        if self.path.is_none() {
            return;
        }
        if on {
            {
                let mut inner = self.lock();
                if inner.enabled && inner.status.status != FlamewakeRunStatus::Failed {
                    return;
                }
                inner.enabled = true;
                inner.restarts = RestartPolicy::new(tokio::runtime::Handle::current());
            }
            return self.spawn().await;
        }
        self.lock().enabled = false;
        self.change(FlamewakeRunStatus::Off, None);
        let child = {
            let mut inner = self.lock();
            inner.restarts.cancel();
            inner.child.as_ref().map(|child| {
                let _ = child.input.send(line(&FlamewakeDaemonAsk::Quit));
                (Arc::clone(&child.kill), child.finished.clone())
            })
        };
        if let Some((kill, mut finished)) = child {
            let late = tokio::time::timeout(QUIT_WAIT, finished.wait_for(|over| *over))
                .await
                .is_err();
            if late {
                kill.notify_one();
                let _ = finished.wait_for(|over| *over).await;
            }
        }
        self.lock().history = History::default();
    }

    /// Sends a line to the engine; false when it is not there.
    pub(super) fn write(&self, ask: &impl Serialize) -> bool {
        let inner = self.lock();
        let Some(child) = &inner.child else {
            return false;
        };
        let _ = child.input.send(line(ask));
        true
    }

    fn tell_engine(&self, ask: &FlamewakeDaemonAsk) {
        if self.lock().enabled {
            self.write(ask);
        }
    }

    pub(super) fn send(&self, ask: &impl Serialize) -> Result<()> {
        match self.write(ask) {
            true => Ok(()),
            false => Err(refuse(
                409,
                ProblemCode::CommandRefused,
                "Flamewake is not running.",
            )),
        }
    }

    pub(super) async fn spawn(&self) {
        let Some(path) = self.path.clone() else {
            return;
        };
        if !self.lock().enabled {
            return;
        }
        self.change(FlamewakeRunStatus::Starting, None);
        {
            let mut inner = self.lock();
            inner.history = History::default();
            inner.needs.clear();
        }
        match self.launch(path).await {
            Ok(()) => {
                self.write(&FlamewakeAsk::Ready);
                if let Some(engine) = self.this.upgrade() {
                    engine.pass.start();
                }
                if !self.lock().homes.is_empty() {
                    self.write(&FlamewakeAsk::Home { on: true });
                }
            }
            Err(_) => self.exited(None),
        }
    }
}

fn line(ask: &impl Serialize) -> String {
    format!("{}\n", serde_json::to_string(ask).unwrap_or_default())
}
