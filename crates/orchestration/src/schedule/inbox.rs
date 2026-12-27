//! News of background commands and subagents that waits for its chat. It lives only as long as Flecten.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_events::job::JobStatus;
use fl_events::{Event, EventKind};
use fl_ports::ProtectText;
use indexmap::IndexMap;

use super::Clock;
use super::monitor::Monitor;
use super::prompt::News;

/// A job of a chat: ids start again with each process, so its start belongs to it.
type JobKey = (String, String, i64);

#[derive(Default)]
struct Waiting {
    news: IndexMap<String, Vec<News>>,
    monitors: IndexMap<String, Vec<Arc<Monitor>>>,
    monitor_jobs: HashSet<JobKey>,
}

/// What waits for each chat.
pub(crate) struct Inbox {
    clock: Clock,
    waiting: Arc<Mutex<Waiting>>,
}

fn lock(waiting: &Mutex<Waiting>) -> MutexGuard<'_, Waiting> {
    waiting.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Inbox {
    pub(crate) fn new(clock: Clock) -> Self {
        Self {
            clock,
            waiting: Arc::default(),
        }
    }

    /// A feed for one watching command; it counts from `attach`.
    pub(crate) fn monitor(
        &self,
        chat: &str,
        description: &str,
        timeout_minutes: u32,
        protect: Option<ProtectText>,
    ) -> Arc<Monitor> {
        let (waiting, chat) = (Arc::clone(&self.waiting), chat.to_owned());
        let attached = Box::new(move |monitor, job: &fl_ports::JobSnapshot| {
            let mut waiting = lock(&waiting);
            waiting
                .monitor_jobs
                .insert((chat.clone(), job.id.clone(), job.started_at));
            waiting
                .monitors
                .entry(chat.clone())
                .or_default()
                .push(monitor);
        });
        Monitor::new(
            description,
            timeout_minutes,
            self.clock.clone(),
            protect,
            attached,
        )
    }

    /// A background command or a subagent that ends while its chat is idle brings the chat back.
    pub(crate) fn note(&self, event: &Event, running: &dyn Fn(&str) -> bool) {
        let leaf = match &event.kind {
            EventKind::WorkerEvent { event } => &event.kind,
            kind => kind,
        };
        let Some(chat) = event.session() else {
            return;
        };
        if let EventKind::SubagentFinished {
            id,
            result,
            cancelled: false,
        } = leaf
            && !running(chat)
        {
            return self.restore(chat, vec![News::Subagent(id.clone(), result.ok)]);
        }
        let EventKind::JobFinished { job, notify, .. } = leaf else {
            return;
        };
        let key = (chat.to_owned(), job.id.clone(), job.started_at);
        if lock(&self.waiting).monitor_jobs.remove(&key) {
            return;
        }
        // shortcut: a command that exits after the last step of a running turn waits for the next
        // run; track which notices a run has read if that ever matters.
        if !*notify || job.status == JobStatus::Stopped || running(chat) {
            return;
        }
        self.restore(chat, vec![News::Job(job.clone())]);
    }

    /// Puts news before what waits already.
    pub(crate) fn restore(&self, chat: &str, mut news: Vec<News>) {
        if news.is_empty() {
            return;
        }
        let mut waiting = lock(&self.waiting);
        let known = waiting.news.entry(chat.to_owned()).or_default();
        news.append(known);
        *known = news;
    }

    /// The chats that have something, or may soon.
    pub(crate) fn chats(&self) -> Vec<String> {
        let mut waiting = lock(&self.waiting);
        waiting.monitors.retain(|_, monitors| {
            monitors.retain(|monitor| !monitor.is_closed());
            !monitors.is_empty()
        });
        let mut chats: Vec<String> = waiting.news.keys().cloned().collect();
        let watching = waiting
            .monitors
            .keys()
            .filter(|chat| !waiting.news.contains_key(*chat));
        chats.extend(watching.cloned());
        chats
    }

    pub(crate) fn due(&self, chat: &str, now: i64) -> bool {
        let waiting = lock(&self.waiting);
        let monitors = waiting.monitors.get(chat).into_iter().flatten();
        waiting.news.contains_key(chat) || monitors.into_iter().any(|monitor| monitor.due(now))
    }

    pub(crate) fn take(&self, chat: &str, now: i64) -> Vec<News> {
        let (mut news, monitors) = {
            let mut waiting = lock(&self.waiting);
            let news = waiting.news.shift_remove(chat).unwrap_or_default();
            (
                news,
                waiting.monitors.get(chat).cloned().unwrap_or_default(),
            )
        };
        news.extend(
            monitors
                .iter()
                .filter_map(|monitor| monitor.take(now))
                .map(News::Monitor),
        );
        news
    }

    /// Stops watching for this chat and drops what waits for it.
    pub(crate) fn silence(&self, chat: &str) {
        let monitors = {
            let mut waiting = lock(&self.waiting);
            waiting.news.shift_remove(chat);
            waiting.monitors.shift_remove(chat).unwrap_or_default()
        };
        monitors.iter().for_each(|monitor| monitor.stop());
    }
}
