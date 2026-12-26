//! What the Talker should hear of the Worker, and when he is woken for it. A result and an incident
//! go out at once, progress only now and then.

use std::time::Duration;

use fl_base::prompt;
use fl_events::EventKind;
use indexmap::IndexMap;
use tokio::task::AbortHandle;
use tokio::time::Instant;

use super::progress::Progress;

/// Least time between two updates about work in progress.
const INTERVAL: Duration = Duration::from_secs(150);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Notice {
    Result,
    Watchdog,
    Progress,
    /// The program ended while the Worker had work.
    Interrupted,
}

/// The end of work without a result, which the Talker hears of while he runs. Otherwise the chat
/// itself shows `text`.
#[derive(Debug, Clone)]
pub(crate) struct Halt {
    pub notice: String,
    pub text: String,
}

/// What to do for the notices that wait.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Plan {
    /// Wake the Talker after the events of this moment.
    Wake(u64),
    /// Look again after some time.
    Update(u64, Duration),
}

/// How the chat stands when a plan is made.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Situation {
    /// The Talker's provider takes requests.
    pub can_wake: bool,
    pub talker_idle: bool,
    /// The Worker works and waits for nobody.
    pub worker_active: bool,
}

impl Situation {
    /// Whether an update about work in progress may go out.
    pub fn is_ready(self) -> bool {
        self.can_wake && self.talker_idle && self.worker_active
    }
}

pub(crate) struct Notices {
    worker_id: String,
    interval: Duration,
    pending: IndexMap<Notice, String>,
    progress: Progress,
    /// When the Talker last heard or said something.
    last_told: Option<Instant>,
    timers: u64,
    wake: Option<u64>,
    update: Option<(u64, AbortHandle)>,
    halt: Option<Halt>,
}

/// A message of the program about the Worker, as the Talker reads it.
pub(crate) fn message(text: &str) -> String {
    format!("{}\n\n{text}", prompt!("worker-notice.md", trim))
}

impl Notices {
    pub fn new(worker_id: &str, interval: Option<Duration>) -> Self {
        Self {
            worker_id: worker_id.to_owned(),
            interval: interval.unwrap_or(INTERVAL),
            pending: IndexMap::new(),
            progress: Progress::default(),
            last_told: None,
            timers: 0,
            wake: None,
            update: None,
            halt: None,
        }
    }

    /// New work begins.
    pub fn start(&mut self) {
        self.clear();
        self.last_told = Some(Instant::now());
    }

    /// Forgets everything about the work so far, except an end that nobody heard of.
    pub fn clear(&mut self) {
        self.wake = None;
        self.end_update();
        self.progress = Progress::default();
        self.pending.clear();
    }

    fn end_update(&mut self) {
        if let Some((_, timer)) = self.update.take() {
            timer.abort();
        }
    }

    pub fn put(&mut self, notice: Notice, text: String) {
        self.pending.insert(notice, text);
    }

    pub fn has(&self, notice: Notice) -> bool {
        self.pending.contains_key(&notice)
    }

    pub fn get(&self, notice: Notice) -> Option<&str> {
        self.pending.get(&notice).map(String::as_str)
    }

    /// Keeps a result that did not reach the Talker, unless there is a newer one.
    pub fn put_back(&mut self, result: String) {
        self.pending.entry(Notice::Result).or_insert(result);
    }

    pub fn drop_alert(&mut self) {
        self.pending.shift_remove(&Notice::Watchdog);
    }

    pub fn set_halt(&mut self, halt: Halt) {
        self.halt = Some(halt);
    }

    pub fn take_halt(&mut self) -> Option<Halt> {
        self.halt.take()
    }

    /// Whether the Talker is about to be woken.
    pub fn is_waking(&self) -> bool {
        self.wake.is_some()
    }

    /// Takes in an event of the Worker; true when it is progress worth telling.
    pub fn observe(&mut self, event: &EventKind) -> bool {
        self.progress.observe(event)
    }

    pub fn note_talker(&mut self) {
        self.last_told = Some(Instant::now());
    }

    /// Everything that waits as one message.
    pub fn take(&mut self) -> Option<String> {
        if let Some(halt) = self.halt.take() {
            self.put_back(halt.notice);
        }
        if !self.has(Notice::Result)
            && let Some(update) = self.progress.take(&self.worker_id)
        {
            self.end_update();
            self.last_told = Some(Instant::now());
            self.pending.insert(Notice::Progress, update);
        }
        let texts: Vec<String> = self.pending.drain(..).map(|(_, text)| text).collect();
        (!texts.is_empty()).then(|| message(&texts.join("\n\n")))
    }

    /// Decides whether to wake the Talker. A decision in force stays.
    pub fn plan(&mut self, now: Situation) -> Option<Plan> {
        let alert = self.has(Notice::Watchdog);
        if self.wake.is_some() || (alert && !now.can_wake) {
            return None;
        }
        self.timers += 1;
        let id = self.timers;
        if alert || self.has(Notice::Result) {
            self.end_update();
            self.wake = Some(id);
            return Some(Plan::Wake(id));
        }
        if !now.is_ready() || self.update.is_some() || !self.progress.has_pending() {
            return None;
        }
        let since = self.last_told.map_or(self.interval, |told| told.elapsed());
        Some(Plan::Update(id, self.interval.saturating_sub(since)))
    }

    /// Keeps the timer of `Plan::Update`.
    pub fn arm(&mut self, id: u64, timer: AbortHandle) {
        self.update = Some((id, timer));
    }

    /// Whether the moment of `Plan::Wake` is still wanted; it comes once.
    pub fn wake_due(&mut self, id: u64) -> bool {
        self.wake.take_if(|wake| *wake == id).is_some()
    }

    /// The same for the timer of `Plan::Update`.
    pub fn update_due(&mut self, id: u64) -> bool {
        self.update.take_if(|(timer, _)| *timer == id).is_some()
    }

    /// The update about work in progress.
    pub fn take_update(&mut self) -> Option<String> {
        let update = self.progress.take(&self.worker_id)?;
        self.last_told = Some(Instant::now());
        Some(message(&update))
    }
}
