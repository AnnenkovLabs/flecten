use std::sync::Arc;

use fl_base::{BoxFuture, Result};
use fl_config::HarnessConfig;
use fl_events::command::RESUME_PROMPT;
use fl_ports::{RecoveryWatch, SessionPool};

/// A run that was active when the process stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveredRun {
    pub session_id: String,
    /// It may go on without the user.
    pub auto_resume: bool,
}

/// The journals and led chats that a restart left behind.
pub trait Recovery: Send + Sync {
    /// Ends in the journals what was left open and gives the runs that were cut off. A session
    /// is left alone once `watch` says it was touched.
    fn mark_interrupted(
        &self,
        watch: Arc<dyn RecoveryWatch>,
    ) -> BoxFuture<'_, Result<Vec<RecoveredRun>>>;

    /// Reports to their leaders the led chats that did not come back.
    fn recover_chats(&self, allowed: bool) -> BoxFuture<'_, Result<()>>;
}

/// What a recovery found and started again.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResumedSessions {
    pub interrupted: Vec<String>,
    pub resumed: Vec<String>,
}

/// Marks what a crash cut off and goes on with the runs where nothing is unclear.
pub async fn resume_interrupted_sessions(
    config: &HarnessConfig,
    recovery: &dyn Recovery,
    pool: &dyn SessionPool,
    allowed: Arc<dyn Fn() -> bool + Send + Sync>,
) -> Result<ResumedSessions> {
    let watch: Arc<dyn RecoveryWatch> = Arc::from(pool.begin_recovery());
    let runs = recovery.mark_interrupted(watch.clone()).await?;
    let mut resumed = Vec::new();
    for run in runs.iter().filter(|run| run.auto_resume) {
        if !allowed() || resumed.len() as u64 >= config.sessions.max_concurrent {
            break;
        }
        let (id, watch, allowed) = (run.session_id.clone(), watch.clone(), allowed.clone());
        let may = Arc::new(move || allowed() && watch.untouched(&id));
        let prompt = RESUME_PROMPT.to_owned();
        // A session that cannot start again stays interrupted; the others still go on.
        if pool
            .resume(run.session_id.clone(), prompt, may)
            .await
            .unwrap_or(false)
        {
            resumed.push(run.session_id.clone());
        }
    }
    recovery.recover_chats(allowed()).await?;
    Ok(ResumedSessions {
        interrupted: runs.into_iter().map(|run| run.session_id).collect(),
        resumed,
    })
}
