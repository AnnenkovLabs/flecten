//! One handle per session: each has its own run, queue, approvals and terminals, so a long task
//! never blocks work in another one. A command goes to the session it names, else to the one in
//! front.

mod guards;
mod handles;
mod history;
mod hosted;
mod recovery;
mod routing;
mod runs;
mod stream;
mod wake;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_base::{Abort, BoxFuture, KeyedSerializer, Result, Serializer, task};
use fl_events::command::StopMode;
use fl_events::context_reference::ContextReference;
use fl_events::{Command, Event, Message, RoutedCommand};
use fl_ports::{
    AtlasAccess, CommandReply, EventListener, HeldHandle, HistoryHold, JournalReplay, PoolUpdate,
    RecoveryWatch, SessionActivity, SessionFactory, SessionPool, SessionUpdate, StampedListener,
    Subscription,
};
use fl_proto::summary_interaction::SummaryInteraction;
use futures_util::future::join_all;

use crate::summary_interactions::SummaryInteractions;
use guards::{Flight, LiveRun};
use hosted::{Hosted, Sessions};
use recovery::Watch;
use stream::EventStream;

/// The open sessions of a workspace.
pub struct Pool(Arc<Inner>);

struct Inner {
    factory: Arc<dyn SessionFactory>,
    /// Finds the files behind the links of a message.
    atlas: Option<Arc<dyn AtlasAccess>>,
    stream: Arc<EventStream>,
    summaries: Arc<SummaryInteractions>,
    sessions: Mutex<Sessions>,
    /// Handles of known sessions are made one after another, so none is made twice.
    creating: Serializer,
    /// Held while the handle for a new chat is made.
    fresh: tokio::sync::Mutex<()>,
    /// Messages for the queue keep the order in which they were sent.
    additions: KeyedSerializer,
    /// Held while the runs are counted and a new one is let in.
    admission: Mutex<()>,
}

impl Pool {
    pub fn new(factory: Arc<dyn SessionFactory>, atlas: Option<Arc<dyn AtlasAccess>>) -> Self {
        let inner = Arc::new_cyclic(|inner: &std::sync::Weak<Inner>| {
            let secrets = {
                let factory = Arc::clone(&factory);
                Arc::new(move || factory.secrets())
            };
            let woken = inner.clone();
            let wake = Arc::new(move || {
                if let Some(inner) = woken.upgrade() {
                    inner.answer_summaries();
                }
            });
            Inner {
                factory,
                atlas,
                stream: EventStream::new(secrets.clone()),
                summaries: SummaryInteractions::new(wake, secrets),
                sessions: Mutex::default(),
                creating: Serializer::new(),
                fresh: tokio::sync::Mutex::new(()),
                additions: KeyedSerializer::new(),
                admission: Mutex::new(()),
            }
        });
        Self(inner)
    }
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, Sessions> {
        self.sessions.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn known(&self, session_id: &str) -> Option<Arc<Hosted>> {
        self.lock().by_id.get(session_id).cloned()
    }

    fn focused(&self) -> Option<Arc<Hosted>> {
        self.lock().focused.clone()
    }

    fn all(&self) -> Vec<Arc<Hosted>> {
        self.lock().all()
    }

    fn registered(&self) -> Vec<(String, Arc<Hosted>)> {
        let sessions = self.lock();
        sessions
            .by_id
            .iter()
            .map(|(id, hosted)| (id.clone(), Arc::clone(hosted)))
            .collect()
    }
}

impl SessionPool for Pool {
    fn send(&self, mut command: RoutedCommand) -> BoxFuture<'static, Result<CommandReply>> {
        let pool = Arc::clone(&self.0);
        if let Command::Run(run) = &command.command {
            command.session_id = command.session_id.or_else(|| run.session_id.clone());
        }
        let target = command
            .session_id
            .clone()
            .or_else(|| pool.focused().and_then(|hosted| hosted.handle.session_id()));
        let flight = Flight::new(&pool, target.as_deref());
        let live = matches!(command.command, Command::Run(_)).then(|| LiveRun::new(&pool));
        let admitted = pool.admit(target.as_deref(), &command.command);
        let place = matches!(command.command, Command::QueueAdd(_)).then(|| {
            pool.additions
                .turn(target.as_deref().unwrap_or_default(), &Abort::new())
        });
        task::detached(
            "session command",
            Box::pin(async move {
                let _open = (flight, live);
                admitted?;
                pool.dispatch(command, target, place).await
            }),
        )
    }

    fn subscribe(&self, listener: EventListener) -> Subscription {
        self.0
            .stream
            .subscribe(Arc::new(move |stamped| listener(&stamped.event)))
    }

    fn subscribe_stamped(&self, listener: StampedListener) -> Subscription {
        self.0.stream.subscribe(listener)
    }

    fn replay(&self, session_id: &str) -> JournalReplay {
        self.0.stream.replay(session_id)
    }

    fn publish(&self, event: Event) {
        self.0.stream.publish(event);
    }

    fn hold_handle(&self, session_id: String) -> BoxFuture<'static, Result<HeldHandle>> {
        let pool = Arc::clone(&self.0);
        let flight = Flight::new(&pool, Some(&session_id));
        task::detached(
            "session handle",
            Box::pin(async move {
                pool.refuse_editing(Some(&session_id))?;
                let hosted = pool.open(&session_id).await?;
                pool.refuse_editing(Some(&session_id))?;
                Ok(HeldHandle {
                    handle: Arc::clone(&hosted.handle),
                    _hold: Box::new(flight),
                })
            }),
        )
    }

    fn activity(&self) -> Vec<SessionActivity> {
        let open = self.0.registered().into_iter();
        open.map(|(session_id, hosted)| SessionActivity {
            session_id,
            peek: hosted.handle.peek(),
        })
        .collect()
    }

    fn is_busy(&self) -> bool {
        let all = {
            let sessions = self.0.lock();
            if sessions.live_runs > 0 || !sessions.editing.is_empty() {
                return true;
            }
            sessions.all()
        };
        all.iter().any(|hosted| hosted.handle.is_busy())
    }

    fn busy(&self, session_id: &str) -> bool {
        self.0
            .known(session_id)
            .is_some_and(|hosted| hosted.handle.is_busy())
    }

    fn running(&self, session_id: &str) -> bool {
        self.0
            .known(session_id)
            .is_some_and(|hosted| hosted.refuses_internal())
    }

    fn waits_for(&self, approval_id: &str) -> bool {
        self.0.owner(approval_id).is_some()
    }

    fn focused(&self) -> Option<String> {
        self.0.focused()?.handle.session_id()
    }

    fn history(&self) -> Vec<Message> {
        self.0
            .focused()
            .map(|hosted| hosted.handle.history())
            .unwrap_or_default()
    }

    fn update(&self, change: PoolUpdate) {
        for hosted in self.0.all() {
            let (id, change) = (hosted.handle.session_id(), Arc::clone(&change));
            hosted
                .handle
                .update(Box::new(move |options| change(id.as_deref(), options)));
        }
    }

    fn update_session(&self, session_id: &str, change: SessionUpdate) {
        if let Some(hosted) = self.0.known(session_id) {
            hosted.handle.update(change);
        }
    }

    fn flush(&self, session_id: Option<String>) -> BoxFuture<'static, Result<()>> {
        let handles = match session_id {
            Some(id) => self.0.known(&id).into_iter().collect(),
            None => self.0.all(),
        };
        Box::pin(async move {
            let flushed = join_all(handles.iter().map(|hosted| hosted.handle.flush())).await;
            flushed.into_iter().collect()
        })
    }

    fn close(&self, session_id: String) -> BoxFuture<'static, Result<()>> {
        self.0.close(&session_id)
    }

    fn hold_history(&self, session_id: String) -> BoxFuture<'static, Result<Box<dyn HistoryHold>>> {
        self.0.hold_history(session_id)
    }

    fn begin_recovery(&self) -> Box<dyn RecoveryWatch> {
        Box::new(Watch::new(&self.0))
    }

    fn resume(
        &self,
        session_id: String,
        prompt: String,
        allowed: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> BoxFuture<'static, Result<bool>> {
        let pool = Arc::clone(&self.0);
        let flight = Flight::new(&pool, Some(&session_id));
        task::detached(
            "session resume",
            Box::pin(async move {
                let _flight = flight;
                pool.resume(&session_id, prompt, &*allowed).await
            }),
        )
    }

    fn receive_summary_interaction(
        &self,
        session_id: &str,
        summary_id: &str,
        event: SummaryInteraction,
    ) {
        let open = {
            let sessions = self.0.lock();
            sessions.by_id.contains_key(session_id) && !sessions.editing.contains(session_id)
        };
        if open {
            self.0.summaries.receive(session_id, summary_id, event);
        }
    }

    fn take_summary_context(&self, session_id: &str) -> Option<ContextReference> {
        self.0.summaries.take(session_id, true)
    }

    fn dispose(&self) -> BoxFuture<'static, ()> {
        let pool = Arc::clone(&self.0);
        let handles = {
            let mut sessions = pool.lock();
            sessions.recovery = None;
            sessions.disposed = true;
            sessions.all()
        };
        pool.summaries.dispose();
        let ended = task::detached(
            "sessions end",
            Box::pin(async move {
                let stop = || Command::Stop {
                    mode: None::<StopMode>,
                    worker_only: false,
                };
                let ending = handles.iter().map(|hosted| {
                    let handle = &hosted.handle;
                    let (busy, stopped) = (handle.is_busy(), handle.send(stop()));
                    async move {
                        if busy {
                            // At once, or the run ends in between and tells of jobs that still run.
                            let _ = tokio::join!(stopped, handle.dispose());
                        } else {
                            let _ = stopped.await;
                            handle.dispose().await;
                        }
                    }
                });
                join_all(ending).await;
                let mut sessions = pool.lock();
                handles.iter().for_each(|hosted| hosted.close());
                sessions.by_id.clear();
                sessions.focused = None;
                sessions.fresh = None;
                Ok(())
            }),
        );
        Box::pin(async move {
            let _ = ended.await;
        })
    }
}
