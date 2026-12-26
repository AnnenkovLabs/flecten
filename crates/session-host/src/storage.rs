//! Journals of all sessions, through the storage service of a module where there is one.

mod local;
mod logs;
mod snapshots;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use fl_base::redact::Redactor;
use fl_base::{Abort, BoxFuture, Error, KeyedSerializer, Result, task, time};
use fl_events::event::TitleSource;
use fl_events::storage::{
    EventEnvelope, ForkSessionOptions, SessionListOptions, SessionSummary, StorageRequest,
};
use fl_events::{Event, EventKind, Validate};
use fl_ports::{
    DeletedSession, HarnessService, ServiceCall, ServiceLive, ServiceNext, ServiceReply, Services,
    SessionLogs, TimedEvent,
};
use fl_store::events::{
    assert_session_id, check_summary, delete_session, fork_session, list_sessions, project_branches,
};
use fl_store::pages::KnownSecrets;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::clean::clean_event;
use local::LocalStorage;
pub use logs::EventLogs;

/// The services of the workspace as they are now.
pub type ServicesSource = Arc<dyn Fn() -> Arc<dyn Services> + Send + Sync>;
/// Loads the modules that may offer the storage, before it is used.
pub type PrepareStorage = Arc<dyn Fn() -> BoxFuture<'static, Result<()>> + Send + Sync>;

/// Everything that reads or writes journals uses the same storage, replay and recovery too.
pub struct SessionStorage {
    local: Arc<LocalStorage>,
    secrets: KnownSecrets,
    services: ServicesSource,
    prepare: PrepareStorage,
    /// Events of a session reach the storage in the order of the calls.
    order: KeyedSerializer,
}

impl SessionStorage {
    pub fn new(
        cwd: PathBuf,
        secrets: KnownSecrets,
        services: ServicesSource,
        prepare: PrepareStorage,
    ) -> Self {
        let local = LocalStorage {
            logs: EventLogs::new(cwd.clone()),
            cwd,
        };
        Self {
            local: Arc::new(local),
            secrets,
            services,
            prepare,
            order: KeyedSerializer::new(),
        }
    }

    pub fn cwd(&self) -> &Path {
        &self.local.cwd
    }

    /// Keys that nothing written may contain.
    pub fn secrets(&self) -> &KnownSecrets {
        &self.secrets
    }

    /// The journal with every branch, and whether it has lines nobody can read.
    pub async fn recorded(&self, session_id: &str) -> Result<(Vec<EventEnvelope>, bool)> {
        let Some(module) = self.module(Some(session_id)).await? else {
            return self.local.read(session_id).await;
        };
        let damaged = Arc::new(AtomicBool::new(false));
        let request = StorageRequest::Read {
            session_id: session_id.into(),
        };
        let envelopes: Vec<EventEnvelope> =
            ask(&self.local, module, request, Arc::clone(&damaged)).await?;
        let mut last = None;
        for envelope in &envelopes {
            if envelope.session_id != session_id || last.is_some_and(|last| envelope.seq <= last) {
                return Err(Error::invalid(
                    "Storage returned an invalid journal order or session",
                ));
            }
            last = Some(envelope.seq);
        }
        Ok((envelopes, damaged.load(Ordering::Relaxed)))
    }

    /// Adds an event to the journal of its session, with keys removed. It takes its place now,
    /// whether or not the result is awaited.
    pub fn write(&self, event: Event) -> BoxFuture<'static, Result<()>> {
        let event = clean_event(event, &Redactor::new(&(self.secrets)()));
        let turn = self
            .order
            .turn(event.session().unwrap_or_default(), &Abort::new());
        let (local, services) = (Arc::clone(&self.local), Arc::clone(&self.services));
        let prepared = (self.prepare)();
        task::detached(
            "session event",
            Box::pin(async move {
                let turn = turn.await?;
                prepared.await?;
                let Some(module) = stored_by_module(&services) else {
                    let written = local.logs.persist(event);
                    drop(turn);
                    return written.await;
                };
                let request = StorageRequest::Append {
                    event: Box::new(event),
                };
                let answer: Value = ask(&local, module, request, Arc::default()).await?;
                if answer.is_null() {
                    return Ok(());
                }
                Err(Error::invalid(
                    "Storage returned an invalid answer to an event",
                ))
            }),
        )
    }

    /// Closes all journals after the events handed over so far.
    pub async fn close_all(&self) -> Result<()> {
        self.local.logs.close_all().await
    }

    /// The services when a module takes part in the storage; checks the id on the way.
    async fn module(&self, session_id: Option<&str>) -> Result<Option<Arc<dyn Services>>> {
        (self.prepare)().await?;
        session_id.map_or(Ok(()), assert_session_id)?;
        Ok(stored_by_module(&self.services))
    }

    async fn summary(
        &self,
        module: Arc<dyn Services>,
        request: StorageRequest,
    ) -> Result<SessionSummary> {
        let mut summary = ask(&self.local, module, request, Arc::default()).await?;
        check_summary(&mut summary)?;
        Ok(summary)
    }
}

impl SessionLogs for SessionStorage {
    fn persist(&self, event: Event) -> BoxFuture<'_, Result<()>> {
        self.write(event)
    }

    fn envelopes<'a>(&'a self, session_id: &'a str) -> BoxFuture<'a, Result<Vec<EventEnvelope>>> {
        Box::pin(async move { Ok(self.recorded(session_id).await?.0) })
    }

    fn read<'a>(&'a self, session_id: &'a str) -> BoxFuture<'a, Result<Vec<TimedEvent>>> {
        Box::pin(async move {
            let (envelopes, _) = self.recorded(session_id).await?;
            Ok(readable_events(
                project_branches(&envelopes)?.take_selected(envelopes),
            ))
        })
    }

    fn list(&self, options: SessionListOptions) -> BoxFuture<'_, Result<Vec<SessionSummary>>> {
        Box::pin(async move {
            let Some(module) = self.module(None).await? else {
                return list_sessions(self.cwd(), options).await;
            };
            let request = StorageRequest::List { options };
            let mut sessions: Vec<SessionSummary> =
                ask(&self.local, module, request, Arc::default()).await?;
            sessions.iter_mut().try_for_each(check_summary)?;
            Ok(sessions)
        })
    }

    fn rename<'a>(
        &'a self,
        session_id: &'a str,
        title: &'a str,
        source: TitleSource,
    ) -> BoxFuture<'a, Result<SessionSummary>> {
        Box::pin(async move {
            let module = self.module(Some(session_id)).await?;
            let title = Redactor::new(&(self.secrets)()).string(title).into_owned();
            // Events that wait for the modules come first.
            drop(self.order.turn(session_id, &Abort::new()).await?);
            let Some(module) = module else {
                return self.local.rename(session_id, &title, source).await;
            };
            let session_id = session_id.into();
            self.summary(
                module,
                StorageRequest::Rename {
                    session_id,
                    title,
                    source: Some(source),
                },
            )
            .await
        })
    }

    fn delete<'a>(&'a self, session_id: &'a str) -> BoxFuture<'a, Result<DeletedSession>> {
        Box::pin(async move {
            let Some(module) = self.module(Some(session_id)).await? else {
                return delete_session(self.cwd(), session_id).await;
            };
            let request = StorageRequest::Delete {
                session_id: session_id.into(),
            };
            ask(&self.local, module, request, Arc::default()).await
        })
    }

    fn fork<'a>(
        &'a self,
        session_id: &'a str,
        options: ForkSessionOptions,
    ) -> BoxFuture<'a, Result<SessionSummary>> {
        Box::pin(async move {
            let Some(module) = self.module(Some(session_id)).await? else {
                return fork_session(self.cwd(), session_id, options).await;
            };
            let session_id = session_id.into();
            self.summary(
                module,
                StorageRequest::Fork {
                    session_id,
                    options,
                },
            )
            .await
        })
    }

    fn indexed(&self) -> BoxFuture<'_, Result<()>> {
        Box::pin(self.local.logs.indexed())
    }

    fn close<'a>(&'a self, session_id: &'a str) -> BoxFuture<'a, Result<()>> {
        self.local.logs.close(session_id)
    }
}

fn stored_by_module(services: &ServicesSource) -> Option<Arc<dyn Services>> {
    Some(services()).filter(|services| services.has(HarnessService::Storage.as_str()))
}

/// Asks the storage of the modules. What they leave to the harness goes to the local one.
async fn ask<T: DeserializeOwned>(
    local: &Arc<LocalStorage>,
    services: Arc<dyn Services>,
    request: StorageRequest,
    damaged: Arc<AtomicBool>,
) -> Result<T> {
    let local = Arc::clone(local);
    let next: ServiceNext = Arc::new(move |call: ServiceCall| {
        let answer = Arc::clone(&local).answer(call.input, Arc::clone(&damaged));
        Box::pin(async move { Ok(ServiceReply::Value(answer.await?)) })
    });
    let input = serde_json::to_value(request)?;
    let call = ServiceCall::new(
        HarnessService::Storage,
        input,
        Abort::new(),
        ServiceLive::default(),
    );
    let answer = services.invoke(call, Some(next)).await?.into_value()?;
    fl_base::json::from_value(answer)
        .map_err(|error| Error::invalid(format!("Storage returned an invalid answer: {error}")))
}

/// Events with their times. One that this version cannot read is left out.
pub(crate) fn readable_events(envelopes: Vec<EventEnvelope>) -> Vec<TimedEvent> {
    let known = envelopes
        .into_iter()
        .filter(|line| !matches!(line.event.kind, EventKind::Unknown(_)));
    let timed = known.filter_map(|mut line| {
        line.event.validate("").ok()?;
        let has_time = line.schema_version > 0;
        let timestamp = has_time.then(|| time::parse_iso(&line.ts)).flatten();
        Some(TimedEvent {
            event: line.event,
            timestamp,
        })
    });
    timed.collect()
}
