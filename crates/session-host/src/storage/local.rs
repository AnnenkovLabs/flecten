//! The storage of the harness itself: files in the state folder of the workspace.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use fl_base::Result;
use fl_base::paths::session_paths;
use fl_events::event::TitleSource;
use fl_events::storage::{EventEnvelope, SessionSummary, StorageRequest};
use fl_store::events::{
    delete_session, fork_session, list_sessions, read_tolerant, rename_session,
};
use serde_json::Value;

use super::logs::EventLogs;

pub(super) struct LocalStorage {
    pub(super) cwd: PathBuf,
    pub(super) logs: EventLogs,
}

impl LocalStorage {
    /// The journal, and whether it has lines nobody can read.
    pub(super) async fn read(&self, id: &str) -> Result<(Vec<EventEnvelope>, bool)> {
        let read = read_tolerant(&session_paths(&self.cwd, id)?.events).await?;
        Ok((read.envelopes, !read.corrupt.is_empty()))
    }

    pub(super) async fn rename(
        &self,
        id: &str,
        title: &str,
        source: TitleSource,
    ) -> Result<SessionSummary> {
        // A chat is announced before its first event is on the disk, and may be named at once.
        self.logs.written(id).await;
        rename_session(&self.cwd, id, title, source).await
    }

    /// Answers a module that builds on this storage.
    pub(super) async fn answer(
        self: Arc<Self>,
        request: Value,
        damaged: Arc<AtomicBool>,
    ) -> Result<Value> {
        let cwd = &self.cwd;
        let reply = match fl_base::json::from_value(request)? {
            StorageRequest::Append { event } => {
                self.logs.persist(*event).await?;
                Ok(Value::Null)
            }
            StorageRequest::Read { session_id } => {
                let (envelopes, broken) = self.read(&session_id).await?;
                damaged.fetch_or(broken, Ordering::Relaxed);
                serde_json::to_value(envelopes)
            }
            StorageRequest::List { options } => {
                serde_json::to_value(list_sessions(cwd, options).await?)
            }
            StorageRequest::Rename {
                session_id,
                title,
                source,
            } => {
                let source = source.unwrap_or(TitleSource::User);
                serde_json::to_value(self.rename(&session_id, &title, source).await?)
            }
            StorageRequest::Delete { session_id } => {
                serde_json::to_value(delete_session(cwd, &session_id).await?)
            }
            StorageRequest::Fork {
                session_id,
                options,
            } => serde_json::to_value(fork_session(cwd, &session_id, options).await?),
        };
        Ok(reply?)
    }
}
