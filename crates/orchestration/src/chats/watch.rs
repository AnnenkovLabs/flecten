//! Follows the pool: what every chat waits for, when a led chat is done, and who to wake.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use fl_base::time::now_ms;
use fl_base::{Abort, BoxFuture, Result, Serializer, task};
use fl_events::approval::PendingApprovalView;
use fl_events::event::ErrorEvent;
use fl_events::{Command, Event, EventKind, RoutedCommand, RunStopReason};
use fl_ports::{Subscription, TimedEvent};
use fl_proto::question::PendingQuestion;
use indexmap::IndexMap;
use tokio::time::Instant;

use super::deps::ChatDeps;
use super::links::{ChatLink, ChatLinks, ChatState};
use crate::started::SETTLE;
/// How long a chat that has answered may wait for its background commands. A build ends within it
/// and starts the chat again; a server never ends and must not hold back the answer.
const COMMANDS: Duration = Duration::from_secs(5 * 60);

#[derive(Default)]
struct Waiting {
    approvals: IndexMap<String, PendingApprovalView>,
    questions: IndexMap<String, PendingQuestion>,
}

#[derive(Default)]
pub(super) struct State {
    waiting: HashMap<String, Waiting>,
    /// Led chats whose run finished, with its stop reason, until they are idle.
    settling: HashMap<String, (RunStopReason, Instant)>,
    /// Leaders being woken right now; their own events must not trigger another attempt.
    pub(super) waking: HashSet<String>,
    events: Option<Subscription>,
}

pub(crate) struct ChatWatch {
    pub(super) deps: Arc<ChatDeps>,
    pub(super) links: Arc<ChatLinks>,
    state: Mutex<State>,
    pub(super) delivery: Serializer,
    pub(super) closed: Abort,
    pub(super) this: Weak<ChatWatch>,
}

impl ChatWatch {
    pub(crate) fn new(deps: Arc<ChatDeps>, links: Arc<ChatLinks>) -> Arc<Self> {
        let watch = Arc::new_cyclic(|this: &Weak<Self>| Self {
            deps,
            links,
            state: Mutex::default(),
            delivery: Serializer::new(),
            closed: Abort::new(),
            this: this.clone(),
        });
        let this = watch.this.clone();
        let events = watch.deps.pool.subscribe(Arc::new(move |event| {
            if let Some(watch) = this.upgrade() {
                watch.note(event);
            }
        }));
        watch.state().events = Some(events);
        watch
    }

    pub(super) fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn questions(&self, chat: &str) -> Vec<PendingQuestion> {
        let state = self.state();
        let waiting = state.waiting.get(chat);
        waiting.map_or(Vec::new(), |waiting| {
            waiting.questions.values().cloned().collect()
        })
    }

    pub(crate) fn approvals(&self, chat: &str) -> Vec<PendingApprovalView> {
        let state = self.state();
        let waiting = state.waiting.get(chat);
        waiting.map_or(Vec::new(), |waiting| {
            waiting.approvals.values().cloned().collect()
        })
    }

    /// The journal of a chat. A run is announced as finished before its last message is on disk.
    pub(crate) async fn read(&self, chat: &str) -> Result<Vec<TimedEvent>> {
        // A failed write was already reported to that chat; what did reach the disk still counts.
        let _ = self.deps.pool.flush(Some(chat.to_owned())).await;
        self.deps.logs.read(chat).await
    }

    /// Does work that an event asks for; a failure is shown in the chat of the event.
    fn follow(&self, chat: &str, work: BoxFuture<'static, Result<()>>) {
        let (this, chat) = (self.this.clone(), chat.to_owned());
        let work = Box::pin(async move {
            let Err(error) = work.await else { return };
            let Some(watch) = this.upgrade().filter(|watch| !watch.closed.is_aborted()) else {
                return;
            };
            let error = ErrorEvent {
                code: "chats_failed".to_owned(),
                message: error.message,
                ..ErrorEvent::default()
            };
            watch.deps.pool.publish(Event::new(&chat, error.into()));
        });
        task::spawn("led chats", work);
    }

    fn note(&self, event: &Event) {
        let Some(chat) = event.session().filter(|_| !self.closed.is_aborted()) else {
            return;
        };
        let leaf = match &event.kind {
            EventKind::WorkerEvent { event } => &event.kind,
            kind => kind,
        };
        let finished = matches!(leaf, EventKind::SessionFinished { .. });
        match leaf {
            EventKind::ApprovalRequested { approval } => {
                let (id, approval) = (approval.id.clone(), (**approval).clone());
                let mut state = self.state();
                state
                    .waiting
                    .entry(chat.to_owned())
                    .or_default()
                    .approvals
                    .insert(id, approval);
            }
            EventKind::ApprovalResolved { id, .. } => {
                if let Some(waiting) = self.state().waiting.get_mut(chat) {
                    waiting.approvals.shift_remove(id);
                }
            }
            EventKind::QuestionRequested { question } => {
                let id = question.id.clone();
                let mut state = self.state();
                let waiting = state.waiting.entry(chat.to_owned()).or_default();
                waiting.questions.insert(id.clone(), question.clone());
                drop(state);
                self.asked(chat, id);
            }
            EventKind::QuestionResolved { resolution } => {
                let open = self.state().waiting.get_mut(chat).is_some_and(|waiting| {
                    waiting.questions.shift_remove(&resolution.id);
                    !waiting.questions.is_empty()
                });
                if !open {
                    let answered = |link: &mut ChatLink| {
                        if link.state == ChatState::Asking {
                            (link.state, link.news) = (ChatState::Working, None);
                        }
                    };
                    self.follow(chat, self.links.update(chat, Box::new(answered)));
                }
            }
            EventKind::SessionStarted(_) => {
                // Any new run of a led chat is new work to report, whoever wrote to it.
                let started = |link: &mut ChatLink| {
                    if !link.state.is_open() {
                        link.turn(ChatState::Working);
                    }
                };
                self.follow(chat, self.links.update(chat, Box::new(started)));
            }
            EventKind::SessionFinished { result } => {
                self.state()
                    .settling
                    .insert(chat.to_owned(), (result.stop_reason, Instant::now()));
                if let Some(watch) = self.this.upgrade() {
                    let own = chat.to_owned();
                    self.follow(chat, Box::pin(async move { watch.settle_late(&own).await }));
                }
            }
            EventKind::JobFinished { .. } => {}
            _ if matches!(event.kind, EventKind::SessionState { .. }) => {}
            _ => return,
        }
        let settles = finished
            || matches!(leaf, EventKind::JobFinished { .. })
            || matches!(event.kind, EventKind::SessionState { .. });
        if settles && let Some(watch) = self.this.upgrade() {
            let own = chat.to_owned();
            let work = async move {
                tokio::time::sleep(SETTLE).await;
                watch.settle(&own).await?;
                watch.wake(&own, finished).await
            };
            self.follow(chat, Box::pin(work));
        }
    }

    fn asked(&self, chat: &str, question: String) {
        let asking = move |link: &mut ChatLink| {
            if link.state.is_open() && !link.question_ids.contains(&question) {
                link.turn(ChatState::Asking);
            }
        };
        let (noted, this) = (self.links.update(chat, Box::new(asking)), self.this.clone());
        let work = async move {
            noted.await?;
            match this.upgrade() {
                Some(watch) => watch.deliver().await,
                None => Ok(()),
            }
        };
        self.follow(chat, Box::pin(work));
    }

    /// Looks again when the commands of the chat had their time.
    async fn settle_late(&self, chat: &str) -> Result<()> {
        if self.closed.sleep(COMMANDS).await.is_err() {
            return Ok(());
        }
        self.settle(chat).await?;
        self.wake(chat, true).await
    }

    async fn settle(&self, chat: &str) -> Result<()> {
        let Some((reason, since)) = self.state().settling.get(chat).copied() else {
            return Ok(());
        };
        if self.closed.is_aborted() || self.deps.pool.busy(chat) {
            return Ok(());
        }
        let ended = matches!(reason, RunStopReason::Done | RunStopReason::End);
        let (queue, jobs) = self.left(chat);
        // Queued messages run on by themselves only after a run that ended well.
        if (ended && queue) || (jobs && since.elapsed() < COMMANDS) {
            return Ok(());
        }
        self.state().settling.remove(chat);
        let state = match reason {
            RunStopReason::Stopped => ChatState::Stopped,
            _ if ended => ChatState::Finished,
            _ => ChatState::Failed,
        };
        // A stop by the leader closed the link already, so this one is the user's.
        let ago = i64::try_from(since.elapsed().as_millis()).unwrap_or(0);
        let at = (state == ChatState::Stopped).then(|| now_ms() - ago);
        let settled = move |link: &mut ChatLink| {
            if link.state.is_open() {
                link.turn(state);
                link.stopped_at = at;
            }
        };
        self.links.update(chat, Box::new(settled)).await
    }

    /// Whether messages wait and whether background commands run in the chat.
    fn left(&self, chat: &str) -> (bool, bool) {
        let activity = self.deps.pool.activity();
        let own = activity.iter().find(|entry| entry.session_id == chat);
        own.map_or((false, false), |own| {
            (own.peek.queue > 0, own.peek.jobs > 0)
        })
    }

    /// The leader was stopped, or stopped these chats itself: none of them may wake it.
    pub(crate) async fn stop(&self, chats: Vec<ChatLink>) -> Result<()> {
        for ChatLink { chat, .. } in chats {
            self.state().settling.remove(&chat);
            let stopped = |link: &mut ChatLink| {
                (link.delivered, link.news) = (true, None);
                if link.state.is_open() {
                    link.state = ChatState::Stopped;
                }
            };
            self.links.update(&chat, Box::new(stopped)).await?;
            let (queue, jobs) = self.left(&chat);
            if self.deps.pool.busy(&chat) || queue || jobs {
                let command = Command::Stop {
                    mode: None,
                    worker_only: false,
                };
                self.deps
                    .pool
                    .send(RoutedCommand {
                        session_id: Some(chat),
                        command,
                    })
                    .await?;
            }
        }
        Ok(())
    }

    /// After a restart nothing runs what was running; only auto-resume may wake a leader for it.
    pub(crate) async fn recover(&self, allowed: bool) -> Result<()> {
        for link in self.links.list().await? {
            if !link.state.is_open() || self.deps.pool.busy(&link.chat) {
                continue;
            }
            let interrupted = move |link: &mut ChatLink| {
                link.turn(ChatState::Interrupted);
                // A leader elsewhere decides itself, so it always gets to hear of it.
                link.delivered = !allowed && link.away.is_none();
            };
            self.links.update(&link.chat, Box::new(interrupted)).await?;
        }
        if allowed {
            self.deliver().await
        } else {
            Ok(())
        }
    }

    pub(crate) fn forget(&self, chat: &str) -> BoxFuture<'static, Result<()>> {
        let mut state = self.state();
        state.waiting.remove(chat);
        state.settling.remove(chat);
        drop(state);
        self.links.forget(chat)
    }

    pub(crate) async fn dispose(&self) {
        self.closed.cancel();
        let events = self.state().events.take();
        drop(events);
        self.links.settled().await;
    }
}
