//! The terminals and jobs of one session.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_base::{BoxFuture, Error, Result};
use fl_ports::{
    Job, JobFinalizer, JobOptions, JobSnapshot, Subscription, TerminalSession, TerminalSettings,
    TerminalStart, Terminals, TerminalsEvent,
};
use futures_util::future::join_all;
use tokio::sync::watch;

use super::job::TerminalJob;
use super::listeners::Listeners;
use super::session::PtySession;

type Listener = Arc<dyn Fn(&TerminalsEvent) + Send + Sync>;

/// Opens terminals and starts jobs. Listeners are called one after another in the order they came.
#[derive(Clone)]
pub struct TerminalManager(Arc<Shared>);

struct Shared {
    settings: Mutex<TerminalSettings>,
    /// In the order they were opened.
    sessions: Mutex<Vec<Arc<PtySession>>>,
    jobs: Mutex<Jobs>,
    listeners: Listeners<Listener>,
}

struct Jobs {
    next: u64,
    list: Vec<Entry>,
}

struct Entry {
    id: String,
    job: Arc<TerminalJob>,
    /// Closed once the end of the job is told, or when nobody will tell it any more.
    settled: watch::Receiver<()>,
}

impl TerminalManager {
    pub fn new(settings: TerminalSettings) -> Self {
        Self(Arc::new(Shared {
            settings: Mutex::new(settings),
            sessions: Mutex::default(),
            jobs: Mutex::new(Jobs {
                next: 1,
                list: Vec::new(),
            }),
            listeners: Listeners::new(),
        }))
    }
}

impl Shared {
    fn emit(&self, event: &TerminalsEvent) {
        for listener in self.listeners.all() {
            listener(event);
        }
    }

    /// Runs the finalizer and then tells the end. A finalizer that fails adds nothing.
    async fn complete(self: Arc<Self>, job: JobSnapshot, finalize: Option<JobFinalizer>) {
        let extra = match finalize {
            Some(finalize) => {
                let work = finalize(job.clone());
                let work = Box::pin(async move { Ok(work.await) });
                let extra = fl_base::task::detached("job finalizer", work).await;
                extra.ok().flatten()
            }
            None => None,
        };
        let notify = lock(&self.settings).notifications;
        self.emit(&TerminalsEvent::JobCompleted { job, notify, extra });
    }
}

impl Terminals for TerminalManager {
    fn settings(&self) -> TerminalSettings {
        lock(&self.0.settings).clone()
    }

    fn configure(&self, settings: TerminalSettings) {
        *lock(&self.0.settings) = settings;
    }

    fn create(&self, id: &str, start: TerminalStart) -> Result<Arc<dyn TerminalSession>> {
        let settings = self.settings();
        let title = start.title.clone().filter(|title| !title.is_empty());
        let mut sessions = lock(&self.0.sessions);
        if sessions.iter().any(|session| session.id() == id) {
            return Err(Error::invalid(format!(
                "Terminal session already exists: {id}"
            )));
        }
        let session = Arc::new(PtySession::start(id, start, &settings)?);
        sessions.push(session.clone());
        drop(sessions);
        self.0.emit(&TerminalsEvent::SessionCreated {
            session: session.clone(),
            title,
        });
        Ok(session)
    }

    fn get(&self, id: &str) -> Option<Arc<dyn TerminalSession>> {
        let sessions = lock(&self.0.sessions);
        let session = sessions.iter().find(|session| session.id() == id)?;
        Some(session.clone())
    }

    fn list(&self) -> Vec<Arc<dyn TerminalSession>> {
        lock(&self.0.sessions)
            .iter()
            .map(|session| session.clone() as Arc<dyn TerminalSession>)
            .collect()
    }

    fn close<'a>(&'a self, id: &'a str) -> BoxFuture<'a, ()> {
        let mut sessions = lock(&self.0.sessions);
        let Some(at) = sessions.iter().position(|session| session.id() == id) else {
            return Box::pin(std::future::ready(()));
        };
        let session = sessions.remove(at);
        drop(sessions);
        let manager = self.0.clone();
        finishing(Box::pin(async move {
            session.dispose().await;
            let id = session.id().to_owned();
            manager.emit(&TerminalsEvent::SessionClosed { id });
        }))
    }

    fn close_all(&self) -> BoxFuture<'static, ()> {
        let sessions = std::mem::take(&mut *lock(&self.0.sessions));
        let jobs = std::mem::take(&mut lock(&self.0.jobs).list);
        let mut ending: Vec<BoxFuture<'static, ()>> =
            sessions.iter().map(|session| session.dispose()).collect();
        for Entry { job, .. } in jobs {
            if job.persistent() {
                job.detach();
            } else {
                let stopping = job.stop();
                ending.push(Box::pin(async move { drop(stopping.await) }));
            }
        }
        let manager = self.0.clone();
        finishing(Box::pin(async move {
            join_all(ending).await;
            for session in sessions {
                let id = session.id().to_owned();
                manager.emit(&TerminalsEvent::SessionClosed { id });
            }
        }))
    }

    fn start_job(
        &self,
        command: &str,
        options: JobOptions,
        finalize: Option<JobFinalizer>,
    ) -> Arc<dyn Job> {
        let settings = self.settings();
        let mut jobs = lock(&self.0.jobs);
        let id = format!("job-{}", jobs.next);
        jobs.next += 1;
        let job = Arc::new(TerminalJob::start(id.clone(), command, options, &settings));
        let (settle, settled) = watch::channel(());
        jobs.list.push(Entry {
            id,
            job: job.clone(),
            settled,
        });
        drop(jobs);
        self.0.emit(&TerminalsEvent::JobStarted {
            job: job.snapshot(),
        });
        // A listener added after the end is called at once, so the start is always told first.
        let manager = self.0.clone();
        let finalize = Mutex::new(finalize);
        job.on_finished(Box::new(move |snapshot| {
            let finalize = finalize
                .into_inner()
                .unwrap_or_else(PoisonError::into_inner);
            fl_base::task::spawn(
                "end of a background job",
                Box::pin(async move {
                    manager.complete(snapshot, finalize).await;
                    drop(settle);
                }),
            );
        }))
        .forget();
        job
    }

    fn get_job(&self, id: &str) -> Option<Arc<dyn Job>> {
        let jobs = lock(&self.0.jobs);
        let entry = jobs.list.iter().find(|entry| entry.id == id)?;
        Some(entry.job.clone())
    }

    fn list_jobs(&self) -> Vec<Arc<dyn Job>> {
        lock(&self.0.jobs)
            .list
            .iter()
            .map(|entry| entry.job.clone() as Arc<dyn Job>)
            .collect()
    }

    fn settled_job(&self, id: &str) -> BoxFuture<'static, ()> {
        let jobs = lock(&self.0.jobs);
        let entry = jobs.list.iter().find(|entry| entry.id == id);
        let settled = entry.map(|entry| entry.settled.clone());
        Box::pin(async move {
            if let Some(mut settled) = settled {
                while settled.changed().await.is_ok() {}
            }
        })
    }

    fn on_event(&self, listener: Listener) -> Subscription {
        self.0.listeners.add(listener)
    }
}

/// Work that goes to its end without the caller.
fn finishing(work: BoxFuture<'static, ()>) -> BoxFuture<'static, ()> {
    let handle = fl_base::task::spawn("close of terminals", work);
    Box::pin(async move {
        let _ = handle.await;
    })
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
