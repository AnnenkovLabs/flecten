//! The open journals of a workspace, one file per session.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_base::paths::session_paths;
use fl_base::{Abort, BoxFuture, Error, KeyedSerializer, Result, Serializer, Turn, task};
use fl_events::{Event, EventKind};
use fl_store::events::{DurableEventLog, assert_session_id, record_session_event};
use futures_util::future::join_all;
use indexmap::IndexMap;

use super::snapshots::Snapshots;
use crate::leaf::leaf;

const MAX_OPEN_LOGS: usize = 32;
/// Where events without a session go.
const SYSTEM: &str = "system";

/// Writes events and tells the list of chats about them. An event is on the disk before the list
/// hears of it, and the list follows on its own: nobody waits for it but `indexed`.
pub struct EventLogs(Arc<Logs>);

struct Logs {
    cwd: PathBuf,
    max_open: usize,
    /// Who may open, close and add to the journal of a session.
    journals: KeyedSerializer,
    /// Keeps what the list is told in the order of the journal.
    index_order: KeyedSerializer,
    index_writes: Serializer,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// The least recently used first.
    open: IndexMap<String, Arc<DurableEventLog>>,
    /// Closed to keep few files open, but not done yet.
    closing: HashSet<String>,
    /// Number of events on their way, by session.
    writing: HashMap<String, usize>,
    snapshots: Snapshots,
    index_failure: Option<Error>,
}

impl EventLogs {
    pub fn new(cwd: PathBuf) -> Self {
        Self::with_limit(cwd, MAX_OPEN_LOGS)
    }

    /// Keeps at most `max_open` idle journals open.
    pub fn with_limit(cwd: PathBuf, max_open: usize) -> Self {
        Self(Arc::new(Logs {
            cwd,
            max_open: max_open.max(1),
            journals: KeyedSerializer::new(),
            index_order: KeyedSerializer::new(),
            index_writes: Serializer::new(),
            state: Mutex::default(),
        }))
    }

    /// Number of open journals.
    pub fn open_count(&self) -> usize {
        self.0.lock().open.len()
    }

    /// Adds an event; the result means that the disk has it. It takes its place now. Pieces of tool
    /// output and states that tell nothing new are left out. A failure of the list surfaces here,
    /// after the next event is safe.
    pub fn persist(&self, event: Event) -> BoxFuture<'static, Result<()>> {
        if matches!(leaf(&event).kind, EventKind::ToolOutput { .. }) {
            return Box::pin(std::future::ready(Ok(())));
        }
        let logs = Arc::clone(&self.0);
        let id = event.session().unwrap_or(SYSTEM).to_owned();
        let turn = {
            let mut state = logs.lock();
            if !state.snapshots.is_news(&event) {
                return Box::pin(std::future::ready(Ok(())));
            }
            *state.writing.entry(id.clone()).or_default() += 1;
            logs.journals.turn(&id, &Abort::new())
        };
        task::detached(
            "journal write",
            Box::pin(async move {
                let written = logs.write(&id, event, turn).await;
                logs.wrote(&id, written.is_ok());
                written?;
                logs.lock().index_failure.take().map_or(Ok(()), Err)
            }),
        )
    }

    /// Waits until the events handed over so far for this session are in its journal.
    pub async fn written(&self, session_id: &str) {
        let Ok(_turn) = self.0.journals.turn(session_id, &Abort::new()).await else {
            return;
        };
        let log = self.0.lock().open.get(session_id).cloned();
        if let Some(log) = log {
            // Whoever wrote the events hears of a failure.
            let _ = log.flush().await;
        }
    }

    /// Waits until the list of chats knows everything written so far.
    pub async fn indexed(&self) -> Result<()> {
        self.0.index_writes.settled().await;
        self.0.lock().index_failure.clone().map_or(Ok(()), Err)
    }

    /// Closes the journal of a session after the events handed over so far.
    pub fn close(&self, session_id: &str) -> BoxFuture<'static, Result<()>> {
        let logs = Arc::clone(&self.0);
        let id = session_id.to_owned();
        let turn = logs.journals.turn(&id, &Abort::new());
        task::detached(
            "journal close",
            Box::pin(async move {
                let turn = turn.await?;
                let log = {
                    let mut state = logs.lock();
                    state.snapshots.forget(&id);
                    state.open.shift_remove(&id)
                };
                let closed = match log {
                    Some(log) => log.close().await,
                    None => Ok(()),
                };
                drop(turn);
                logs.index_order.settled(&id).await;
                logs.index_writes.settled().await;
                closed
            }),
        )
    }

    pub async fn close_all(&self) -> Result<()> {
        let ids: Vec<String> = {
            let mut state = self.0.lock();
            state.snapshots.clear();
            let busy = state.closing.iter().chain(state.writing.keys());
            busy.chain(state.open.keys())
                .cloned()
                .collect::<HashSet<_>>()
                .into_iter()
                .collect()
        };
        let closed = join_all(ids.iter().map(|id| self.close(id))).await;
        closed.into_iter().collect()
    }
}

impl Logs {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn write(
        self: &Arc<Self>,
        id: &str,
        event: Event,
        turn: BoxFuture<'static, Result<Turn>>,
    ) -> Result<()> {
        let turn = turn.await?;
        let log = self.open(id).await?;
        let written = log.append(event.clone(), true);
        let place = self.index_order.turn(id, &Abort::new());
        // The next event may join this one in the same sync.
        drop(turn);
        written.await?;
        let place = place.await?;
        let indexed = record_session_event(&self.cwd, &event);
        let logs = Arc::clone(self);
        let watch = async move {
            if let Err(error) = indexed.await {
                logs.lock().index_failure.get_or_insert(error);
            }
            Ok(())
        };
        drop(
            self.index_writes
                .run("session index", Box::pin(watch), &Abort::new()),
        );
        drop(place);
        Ok(())
    }

    fn wrote(self: &Arc<Self>, id: &str, ok: bool) {
        let mut state = self.lock();
        if let Some(count) = state.writing.get_mut(id) {
            *count -= 1;
            if *count == 0 {
                state.writing.remove(id);
            }
        }
        if !ok {
            state.snapshots.forget(id);
        }
        self.close_extra(&mut state);
    }

    /// The journal of the session. Only who has the turn of the session may ask.
    async fn open(self: &Arc<Self>, id: &str) -> Result<Arc<DurableEventLog>> {
        {
            let mut state = self.lock();
            if let Some(log) = state.open.shift_remove(id) {
                state.open.insert(id.into(), Arc::clone(&log));
                return Ok(log);
            }
        }
        assert_session_id(id)?;
        let path = session_paths(&self.cwd, id)?.events;
        let log = Arc::new(DurableEventLog::open(&path, id).await?);
        let mut state = self.lock();
        state.open.insert(id.into(), Arc::clone(&log));
        self.close_extra(&mut state);
        Ok(log)
    }

    /// Closes the journals that were not used for the longest time.
    fn close_extra(self: &Arc<Self>, state: &mut State) {
        while state.open.len() > self.max_open {
            let idle = state
                .open
                .keys()
                .find(|id| !state.writing.contains_key(*id))
                .cloned();
            let Some((id, log)) = idle.and_then(|id| state.open.shift_remove_entry(&id)) else {
                return;
            };
            state.snapshots.forget(&id);
            state.closing.insert(id.clone());
            let turn = self.journals.turn(&id, &Abort::new());
            let logs = Arc::clone(self);
            task::spawn(
                "journal close",
                Box::pin(async move {
                    let _turn = turn.await;
                    // A failed write was told to whoever wrote.
                    let _ = log.close().await;
                    logs.lock().closing.remove(&id);
                }),
            );
        }
    }
}
