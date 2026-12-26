//! One timer for everything that is due. A busy chat gets all that waits for it in one internal run,
//! which is never counted as words of the user.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use fl_base::paths::session_paths;
use fl_base::redact::redact;
use fl_base::{Abort, Error, Result, task};
use fl_ports::{
    ChatNames, ModelSelection, MonitorFeed, Monitors, ProtectText, SessionPool, Subscription,
};
use fl_proto_services::schedule::{ScheduleSave, ScheduleView, SchedulesEvent};
use serde_json::{Value, json};
use tokio::task::JoinHandle;

use super::Clock;
use super::edit::{saved, unknown, view_of};
use super::inbox::Inbox;
use super::store::{Edit, ScheduleStore};
use crate::ReadConfig;
use crate::models::checked_choice;

const TICK: Duration = Duration::from_secs(1);

/// What the schedules of a runtime work with.
pub struct ScheduleOptions {
    pub cwd: PathBuf,
    pub config: ReadConfig,
    pub pool: Arc<dyn SessionPool>,
    pub models: Arc<dyn ModelSelection>,
    pub names: Arc<dyn ChatNames>,
    /// Whether the user trusts the project. Nothing runs before.
    pub trusted: Arc<dyn Fn() -> bool + Send + Sync>,
    /// Sends a message to every window: `schedules.changed` and errors.
    pub broadcast: Arc<dyn Fn(Value) + Send + Sync>,
    pub clock: Clock,
}

/// The saved schedules and wake-ups of a project, and the news of background commands.
pub struct ScheduleService {
    pub(super) options: ScheduleOptions,
    pub(super) store: ScheduleStore,
    pub(super) inbox: Inbox,
    state: Mutex<State>,
    pub(super) ticking: tokio::sync::Mutex<()>,
    stop: Abort,
    pub(super) this: Weak<ScheduleService>,
}

/// When to try again what did not start.
#[derive(Clone, Copy, Default)]
pub(super) struct Wait {
    pub(super) until: i64,
    pub(super) tries: u32,
}

/// The chat a new-chat entry gets, kept until its run starts, with the model it was given.
#[derive(Clone, Default)]
pub(super) struct Fresh {
    pub(super) chat: String,
    pub(super) model: Option<String>,
}

#[derive(Default)]
pub(super) struct State {
    events: Option<Subscription>,
    timer: Option<JoinHandle<()>>,
    /// Entries asked to run now.
    pub(super) forced: HashSet<String>,
    pub(super) running: HashSet<String>,
    pub(super) sending: HashSet<String>,
    /// By entry and by chat.
    pub(super) wait: HashMap<String, Wait>,
    pub(super) fresh: HashMap<String, Fresh>,
    pub(super) runs: Vec<JoinHandle<()>>,
}

impl State {
    pub(super) fn ready(&self, key: &str, now: i64) -> bool {
        self.wait.get(key).is_none_or(|wait| wait.until <= now)
    }
}

impl ScheduleService {
    /// Notes background commands from now on; `start` begins to act on what is due.
    pub fn new(options: ScheduleOptions) -> Arc<Self> {
        let service = Arc::new_cyclic(|this: &Weak<Self>| Self {
            store: ScheduleStore::new(&options.cwd),
            inbox: Inbox::new(Arc::clone(&options.clock)),
            state: Mutex::default(),
            ticking: tokio::sync::Mutex::new(()),
            stop: Abort::new(),
            this: this.clone(),
            options,
        });
        let this = service.this.clone();
        let events = service.options.pool.subscribe(Arc::new(move |event| {
            if let Some(service) = this.upgrade() {
                service
                    .inbox
                    .note(event, &|chat| service.options.pool.running(chat));
            }
        }));
        service.state().events = Some(events);
        service
    }

    pub(super) fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn now(&self) -> i64 {
        (self.options.clock)()
    }

    pub(super) fn is_closed(&self) -> bool {
        self.stop.is_aborted()
    }

    /// Called after interrupted chats were resumed, so a due run never gets in their way.
    pub fn start(&self) {
        let mut state = self.state();
        if self.is_closed() || state.timer.is_some() {
            return;
        }
        let (this, stop) = (self.this.clone(), self.stop.clone());
        let work = Box::pin(async move {
            while stop.sleep(TICK).await.is_ok() {
                let Some(service) = this.upgrade() else {
                    return;
                };
                service.kick();
            }
        });
        state.timer = Some(task::spawn("schedules", work));
    }

    pub(super) fn report(&self, error: &Error) {
        let message = redact(&error.message);
        let error = json!({ "type": "error", "code": "schedule_failed", "message": message });
        (self.options.broadcast)(error);
    }

    pub(super) async fn change(&self, edit: Edit) -> Result<()> {
        let Some(entries) = self.store.change(edit).await? else {
            return Ok(());
        };
        let schedules = entries.into_iter().map(view_of).collect();
        (self.options.broadcast)(serde_json::to_value(SchedulesEvent::Changed { schedules })?);
        Ok(())
    }

    /// Whether the chat still has its journal.
    pub(super) fn exists(&self, chat: &str) -> bool {
        session_paths(&self.options.cwd, chat).is_ok_and(|paths| paths.events.exists())
    }

    /// The schedules of the chats that still exist.
    pub async fn list(&self) -> Result<Vec<ScheduleView>> {
        if let Some(this) = self.this.upgrade() {
            self.change(Box::new(move |mut entries| {
                entries.retain(|entry| entry.new_chat || this.exists(&entry.chat));
                Ok(entries)
            }))
            .await?;
        }
        Ok(self.store.list().await?.into_iter().map(view_of).collect())
    }

    /// Creates or changes a schedule from the fields of `schedules.save`.
    pub async fn save(&self, input: Value) -> Result<ScheduleView> {
        let input = ScheduleSave::parse(input)?;
        if let Some(model) = &input.model {
            checked_choice(&(self.options.config)(), model, None)?;
        }
        let now = self.now();
        let (tell, told) = tokio::sync::oneshot::channel();
        self.change(Box::new(move |entries| {
            let (entry, entries) = saved(entries, input, now)?;
            let _ = tell.send(entry);
            Ok(entries)
        }))
        .await?;
        let entry = told
            .await
            .map_err(|_| Error::internal("The schedule was not saved."))?;
        self.state().wait.remove(&entry.id);
        Ok(view_of(entry))
    }

    /// Removes a schedule. A run of it goes on.
    pub async fn delete(&self, id: &str) -> Result<()> {
        self.find(id).await?;
        {
            let mut state = self.state();
            state.forced.remove(id);
            state.fresh.remove(id);
        }
        let id = id.to_owned();
        self.change(Box::new(move |mut entries| {
            entries.retain(|entry| entry.id != id);
            Ok(entries)
        }))
        .await
    }

    /// Runs a schedule now, whenever it is planned.
    pub async fn run(&self, id: &str) -> Result<()> {
        self.find(id).await?;
        if !(self.options.trusted)() {
            return Err(Error::invalid("Accept project trust to run schedules."));
        }
        {
            let mut state = self.state();
            state.wait.remove(id);
            state.forced.insert(id.to_owned());
        }
        self.kick();
        Ok(())
    }

    async fn find(&self, id: &str) -> Result<()> {
        let known = self.store.list().await?.iter().any(|entry| entry.id == id);
        known.then_some(()).ok_or_else(|| unknown(id))
    }

    /// A deleted chat takes what targets it along.
    pub async fn forget(&self, chat: &str) -> Result<()> {
        self.silence(chat);
        let chat = chat.to_owned();
        self.change(Box::new(move |mut entries| {
            entries.retain(|entry| entry.new_chat || entry.chat != chat);
            Ok(entries)
        }))
        .await
    }

    pub(super) fn silence(&self, chat: &str) {
        self.inbox.silence(chat);
        self.state().wait.remove(chat);
    }

    /// True while this runtime has to stay alive for something to happen later.
    pub async fn holds(&self) -> Result<bool> {
        if !self.inbox.chats().is_empty() {
            return Ok(true);
        }
        let entries = self.store.list().await?;
        Ok(entries
            .iter()
            .any(|entry| entry.enabled && entry.next_run.is_some()))
    }

    /// Stops the timer and waits until the file is written.
    pub async fn dispose(&self) {
        self.stop.cancel();
        let events = self.state().events.take();
        drop(events);
        self.store.settled().await;
    }
}

impl Monitors for ScheduleService {
    fn monitor(
        &self,
        chat: &str,
        description: &str,
        timeout_minutes: u32,
        protect: Option<ProtectText>,
    ) -> Arc<dyn MonitorFeed> {
        self.inbox
            .monitor(chat, description, timeout_minutes, protect)
    }
}
