//! Finished chats: listing, deleting and what becomes too old.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use fl_base::fs::expired_dirs;
use fl_base::paths::project_paths;
use fl_base::time::{now_ms, parse_iso};
use fl_base::{Abort, BoxFuture, Error, Result, Serializer, task};
use fl_config::SessionsConfig;
use fl_events::storage::{SessionListOptions, SessionSummary};
use fl_ports::{DeletedSession, SessionLogs, SessionPool};
use fl_proto_services::moves::MoveMarkState;
use fl_store::events::is_valid_session_id;
use fl_store::queue::load_queue;

const DAY_MS: i64 = 86_400_000;

/// Frees what else belongs to a deleted session.
pub type ForgetSession = Arc<dyn Fn(String) -> BoxFuture<'static, ()> + Send + Sync>;

/// The saved chats of a workspace.
#[derive(Clone)]
pub struct SavedSessions(Arc<Saved>);

struct Saved {
    cwd: PathBuf,
    policy: Arc<dyn Fn() -> SessionsConfig + Send + Sync>,
    pool: Arc<dyn SessionPool>,
    logs: Arc<dyn SessionLogs>,
    forget: ForgetSession,
    maintenance: Serializer,
}

impl SavedSessions {
    pub fn new(
        cwd: PathBuf,
        policy: Arc<dyn Fn() -> SessionsConfig + Send + Sync>,
        pool: Arc<dyn SessionPool>,
        logs: Arc<dyn SessionLogs>,
        forget: ForgetSession,
    ) -> Self {
        let maintenance = Serializer::new();
        Self(Arc::new(Saved {
            cwd,
            policy,
            pool,
            logs,
            forget,
            maintenance,
        }))
    }

    /// Moves old chats to the trash and empties the trash of what lay there long enough. Only what
    /// is in the trash is ever deleted for good.
    pub fn maintain(&self) -> BoxFuture<'static, Result<()>> {
        let saved = Arc::clone(&self.0);
        let work = Box::pin(async move { saved.maintain(now_ms()).await });
        self.0
            .maintenance
            .run("session retention", work, &Abort::new())
    }

    /// Waits for the maintenance in progress.
    pub fn settled(&self) -> BoxFuture<'static, ()> {
        self.0.maintenance.settled()
    }

    /// Newest first, without what became too old. A chat that cannot be moved away does not keep
    /// the others from the list.
    pub async fn list(&self, options: SessionListOptions) -> Result<Vec<SessionSummary>> {
        let _ = self.maintain().await;
        self.0.logs.list(options).await
    }

    /// Moves a chat to the trash. The caller has to confirm it.
    pub async fn delete(&self, session_id: &str, confirmed: bool) -> Result<DeletedSession> {
        if !confirmed {
            return Err(Error::invalid("delete requires confirm: true"));
        }
        if self.0.pool.busy(session_id) {
            return Err(Error::invalid(
                "Stop the active run before deleting this task.",
            ));
        }
        self.0.close(session_id).await?;
        let deleted = self.0.logs.delete(session_id).await?;
        (self.0.forget)(session_id.into()).await;
        Ok(deleted)
    }
}

impl Saved {
    async fn close(&self, session_id: &str) -> Result<()> {
        self.pool.close(session_id.into()).await?;
        self.logs.close(session_id).await
    }

    /// The first failure is told after the rest was done.
    async fn maintain(&self, now: i64) -> Result<()> {
        let policy = (self.policy)();
        let cutoff = now - days(policy.retention_days);
        let mut done = Ok(());
        let sessions = self.logs.list(SessionListOptions::default()).await?;
        for (index, session) in (0_u64..).zip(sessions) {
            let is_recent = parse_iso(&session.updated_at).is_none_or(|at| at >= cutoff);
            if (index < policy.max_sessions && is_recent) || self.is_kept(&session) {
                continue;
            }
            done = done.and(self.archive(&session.id).await);
        }
        let trash = project_paths(&self.cwd).flecten.join("trash");
        done.and(empty_trash(trash, now - days(policy.trash_days)).await)
    }

    async fn archive(&self, session_id: &str) -> Result<()> {
        self.close(session_id).await?;
        (self.forget)(session_id.into()).await;
        // Somebody may have opened it again meanwhile.
        if !self.is_at_work(session_id) {
            self.logs.delete(session_id).await?;
        }
        Ok(())
    }

    /// Whether the chat stays however old it is: it is not finished, or messages wait in it.
    fn is_kept(&self, session: &SessionSummary) -> bool {
        session.running == Some(true)
            || session.interrupted == Some(true)
            || session
                .moved
                .as_ref()
                .is_some_and(|moved| moved.state == MoveMarkState::Leaving)
            || self.is_at_work(&session.id)
            || load_queue(&self.cwd, &session.id).is_some_and(|queue| !queue.items.is_empty())
    }

    fn is_at_work(&self, session_id: &str) -> bool {
        self.pool.activity().iter().any(|open| {
            let peek = &open.peek;
            open.session_id == session_id
                && (peek.running || peek.queue > 0 || peek.jobs > 0 || peek.approvals > 0)
        })
    }
}

fn days(count: u64) -> i64 {
    i64::try_from(count)
        .unwrap_or(i64::MAX)
        .saturating_mul(DAY_MS)
}

/// Deletes the chats that reached the trash before `cutoff`.
fn empty_trash(trash: PathBuf, cutoff: i64) -> BoxFuture<'static, Result<()>> {
    task::blocking(
        "empty trash",
        Box::new(move || {
            let remove = |path: &Path| {
                std::fs::remove_dir_all(path).map_err(|error| Error::file("remove", path, error))
            };
            let expired = expired_dirs(&trash, cutoff, is_valid_session_id)?;
            expired
                .iter()
                .map(|path| remove(path))
                .fold(Ok(()), Result::and)
        }),
    )
}
