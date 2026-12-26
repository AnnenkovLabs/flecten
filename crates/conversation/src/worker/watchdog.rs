//! Notices that the Worker is stuck: a silent terminal, a loop of the model, a limit of the provider.
//! What the Talker may do about it ends with progress, a stop or a new execution.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use fl_base::error::LimitKind;
use fl_base::hash::uuid;
use fl_base::time::local_date_time;
use fl_base::{Error, Result};
use fl_events::EventKind;
use fl_events::event::{ErrorEvent, RetryFailureKind};
use fl_ports::{
    CloseTerminal, StuckKind, Subscription, TerminalEvent, TerminalSession, TerminalWatchEnd,
};
use fl_proto::str_enum;
use indexmap::IndexMap;
use serde::Serialize;
use tokio::task::AbortHandle;

const SILENCE: Duration = Duration::from_secs(30);
const LOOP: &str = "loop";
const PROVIDER: &str = "provider";
const TOO_MANY_REQUESTS: i64 = 429;

str_enum!(IncidentKind {
    SilentPty = "silent_pty", WaitingInput = "waiting_input", Timeout = "timeout",
    DoomLoop = "doom_loop", RateLimit = "rate_limit",
});

/// Something that keeps the Worker from going on.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Incident {
    kind: IncidentKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    cause: Option<StuckKind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    until: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    attempt: Option<u64>,
    incident_id: String,
}

impl Incident {
    fn new(kind: IncidentKind) -> Self {
        Self {
            kind,
            cause: None,
            until: None,
            attempt: None,
            incident_id: String::new(),
        }
    }
}

/// Told what the Talker should hear, and with `None` that nothing is wrong any more. It is called
/// under a lock, so it only passes the text on.
pub(crate) type Notify = Arc<dyn Fn(Option<String>) + Send + Sync>;

/// Watches one execution of the Worker at a time.
#[derive(Clone)]
pub(crate) struct Watchdog(Arc<Inner>);

struct Inner {
    silence: Duration,
    notify: Notify,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    active: bool,
    alerts: IndexMap<String, Incident>,
    /// Kinds the Talker heard of in this execution.
    announced: HashSet<&'static str>,
    terminals: HashMap<String, Watched>,
    /// Closes the terminal of an incident.
    close: HashMap<String, CloseTerminal>,
    next: u64,
}

/// A terminal whose command runs.
struct Watched {
    /// Tells this watch from an earlier one of the same terminal.
    id: u64,
    /// The command waits for something; the next output ends the watch.
    waiting: bool,
    timer: Option<AbortHandle>,
    close: CloseTerminal,
    listening: Option<Subscription>,
}

impl Drop for Watched {
    fn drop(&mut self) {
        if let Some(timer) = &self.timer {
            timer.abort();
        }
    }
}

impl Watchdog {
    /// `silence` is how long a terminal may say nothing.
    pub fn new(notify: Notify, silence: Option<Duration>) -> Self {
        Self(Arc::new(Inner {
            silence: silence.unwrap_or(SILENCE),
            notify,
            state: Mutex::default(),
        }))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn start(&self) {
        self.clear();
        self.state().active = true;
    }

    pub fn clear(&self) {
        let old = {
            let mut state = self.state();
            let next = state.next;
            let old = std::mem::replace(
                &mut *state,
                State {
                    next,
                    ..State::default()
                },
            );
            (self.0.notify)(None);
            old
        };
        // Ending a subscription takes the lock of the terminal, so it happens without ours.
        drop(old);
    }

    /// What is wrong now.
    pub fn view(&self) -> Vec<Incident> {
        self.state().alerts.values().cloned().collect()
    }

    fn raise(
        &self,
        state: &mut State,
        key: &str,
        incident: Incident,
        close: Option<CloseTerminal>,
    ) {
        if !state.active {
            return;
        }
        let known = state.alerts.get(key).map(|known| known.incident_id.clone());
        let incident = Incident {
            incident_id: known.unwrap_or_else(uuid),
            ..incident
        };
        let id = incident.incident_id.clone();
        if let Some(close) = close {
            state.close.insert(id.clone(), close);
        }
        let kind = incident.kind.as_str();
        let detail = match (incident.cause, incident.until) {
            (Some(cause), _) => cause.as_str().to_owned(),
            (None, Some(until)) => format!("retry at {}", local_date_time(until)),
            (None, None) => String::new(),
        };
        state.alerts.insert(key.to_owned(), incident);
        if state.announced.insert(kind) {
            (self.0.notify)(Some(format!(
                "Worker watchdog: {kind} {detail}\nIncident ID: {id}"
            )));
        }
    }

    fn resolve(&self, state: &mut State, key: &str) {
        let Some(old) = state.alerts.shift_remove(key) else {
            return;
        };
        state.close.remove(&old.incident_id);
        if state.alerts.is_empty() {
            (self.0.notify)(None);
        }
    }

    /// The loop found that the model goes in circles, or with `None` that it works again.
    pub fn stuck(&self, cause: Option<StuckKind>) {
        let mut state = self.state();
        match cause {
            Some(_) => {
                let incident = Incident {
                    cause,
                    ..Incident::new(IncidentKind::DoomLoop)
                };
                self.raise(&mut state, LOOP, incident, None);
            }
            None => self.resolve(&mut state, LOOP),
        }
    }

    pub fn observe(&self, event: &EventKind) {
        let mut state = self.state();
        match event {
            EventKind::ProviderRetry {
                kind: RetryFailureKind::RateLimit,
                until,
                attempt,
                ..
            } => {
                let incident = Incident {
                    until: Some(*until),
                    attempt: Some(*attempt),
                    ..Incident::new(IncidentKind::RateLimit)
                };
                self.raise(&mut state, PROVIDER, incident, None);
            }
            EventKind::Error(error) if is_rate_limit(error) => {
                let incident = Incident {
                    until: error.reset_at.filter(|at| *at != 0),
                    ..Incident::new(IncidentKind::RateLimit)
                };
                self.raise(&mut state, PROVIDER, incident, None);
            }
            EventKind::MessageFinished(_) => self.resolve(&mut state, PROVIDER),
            EventKind::SteerApplied(_) => self.resolve(&mut state, LOOP),
            _ => {}
        }
    }

    /// Watches the output of a terminal while a command of the Worker runs in it. The returned
    /// closure ends the watch, or says what the command waits for.
    pub fn watch(
        &self,
        session: Arc<dyn TerminalSession>,
        close: CloseTerminal,
    ) -> Box<dyn FnOnce(TerminalWatchEnd) + Send + Sync> {
        let key = format!("pty:{}", session.id());
        let (id, old) = {
            let mut state = self.state();
            if !state.active {
                return Box::new(|_| {});
            }
            let old = state.terminals.remove(&key);
            if old.is_some() {
                self.resolve(&mut state, &key);
            }
            state.next += 1;
            let id = state.next;
            let watched = Watched {
                id,
                waiting: false,
                timer: Some(self.arm(&key, id)),
                close,
                listening: None,
            };
            state.terminals.insert(key.clone(), watched);
            (id, old)
        };
        drop(old);
        let (watchdog, watched) = (Arc::downgrade(&self.0), key.clone());
        let listening = session.on_event(Arc::new(move |event| {
            if let Some(inner) = watchdog.upgrade() {
                Self(inner).heard(&watched, id, event);
            }
        }));
        // The command may be over already; then the subscription ends here.
        let late = {
            let mut state = self.state();
            match state.terminals.get_mut(&key).filter(|known| known.id == id) {
                Some(known) => {
                    known.listening = Some(listening);
                    None
                }
                None => Some(listening),
            }
        };
        drop(late);
        let watchdog = self.clone();
        Box::new(move |end| watchdog.ended(&key, id, end))
    }

    fn arm(&self, key: &str, id: u64) -> AbortHandle {
        let (inner, key, silence) = (Arc::downgrade(&self.0), key.to_owned(), self.0.silence);
        let timer = fl_base::task::spawn(
            "terminal watchdog",
            Box::pin(async move {
                tokio::time::sleep(silence).await;
                if let Some(inner) = inner.upgrade() {
                    Self(inner).silent(&key, id);
                }
            }),
        );
        timer.abort_handle()
    }

    fn silent(&self, key: &str, id: u64) {
        let mut state = self.state();
        let watched = state.terminals.get(key);
        let watched = watched.filter(|watched| watched.id == id && !watched.waiting);
        if let Some(close) = watched.map(|watched| watched.close.clone()) {
            let incident = Incident::new(IncidentKind::SilentPty);
            self.raise(&mut state, key, incident, Some(close));
        }
    }

    fn heard(&self, key: &str, id: u64, event: &TerminalEvent) {
        let is_output = matches!(event, TerminalEvent::Data { .. });
        let mut state = self.state();
        let Some(watched) = state.terminals.get_mut(key).filter(|known| known.id == id) else {
            return;
        };
        if is_output && !watched.waiting {
            if let Some(old) = watched.timer.replace(self.arm(key, id)) {
                old.abort();
            }
            self.resolve(&mut state, key);
            return;
        }
        let over = state.terminals.remove(key);
        self.resolve(&mut state, key);
        drop(state);
        drop(over);
    }

    fn ended(&self, key: &str, id: u64, end: TerminalWatchEnd) {
        let kind = match end {
            TerminalWatchEnd::Finished => None,
            TerminalWatchEnd::WaitingInput => Some(IncidentKind::WaitingInput),
            TerminalWatchEnd::Timeout => Some(IncidentKind::Timeout),
        };
        let mut state = self.state();
        let Some(watched) = state.terminals.get_mut(key).filter(|known| known.id == id) else {
            return;
        };
        let Some(kind) = kind else {
            let over = state.terminals.remove(key);
            self.resolve(&mut state, key);
            drop(state);
            drop(over);
            return;
        };
        if let Some(timer) = watched.timer.take() {
            timer.abort();
        }
        watched.waiting = true;
        let close = watched.close.clone();
        self.raise(&mut state, key, Incident::new(kind), Some(close));
    }

    /// Closes the terminal of an incident.
    pub async fn kill(&self, incident_id: &str) -> Result<()> {
        let (close, over) = {
            let mut state = self.state();
            let Some(close) = state.close.get(incident_id).cloned() else {
                return Err(Error::invalid(
                    "No stalled Worker terminal for this incident",
                ));
            };
            let stalled =
                |(_, incident): &(&String, &Incident)| incident.incident_id == incident_id;
            let key = state
                .alerts
                .iter()
                .find(stalled)
                .map(|(key, _)| key.clone());
            let over = key.and_then(|key| {
                let over = state.terminals.remove(&key);
                self.resolve(&mut state, &key);
                over
            });
            (close, over)
        };
        drop(over);
        close().await
    }

    /// Whether the loop of this incident is all that is wrong, so a new start can help.
    pub fn can_restart(&self, incident_id: &str) -> bool {
        let state = self.state();
        let stuck = state.alerts.get(LOOP);
        stuck.is_some_and(|stuck| stuck.incident_id == incident_id)
            && !state.alerts.contains_key(PROVIDER)
            && state.terminals.is_empty()
    }
}

fn is_rate_limit(error: &ErrorEvent) -> bool {
    error.limit == Some(LimitKind::Rate) || error.status == Some(TOO_MANY_REQUESTS)
}
