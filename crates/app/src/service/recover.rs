//! Going on with the chats that the last process left in the middle of a run.

use std::sync::Arc;

use fl_app_config::{RecoveredRun, Recovery, ResumedSessions, resume_interrupted_sessions};
use fl_base::{BoxFuture, Result};
use fl_ports::RecoveryWatch;
use fl_session_host::{auto_resumable, mark_interrupted};

use super::AppService;

impl Recovery for AppService {
    fn mark_interrupted(
        &self,
        watch: Arc<dyn RecoveryWatch>,
    ) -> BoxFuture<'_, Result<Vec<RecoveredRun>>> {
        Box::pin(async move {
            let untouched = move |id: &str| watch.untouched(id);
            let runs = mark_interrupted(self.logs(), &untouched).await?;
            let resumable = auto_resumable(&self.config(), &runs);
            let recovered = runs.iter().map(|run| RecoveredRun {
                session_id: run.session_id.clone(),
                auto_resume: resumable
                    .iter()
                    .any(|other| other.session_id == run.session_id),
            });
            Ok(recovered.collect())
        })
    }

    fn recover_chats(&self, allowed: bool) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            match &self.led {
                Some(led) => led.recover(allowed).await,
                None => Ok(()),
            }
        })
    }
}

impl AppService {
    /// Marks the runs that a crash cut off and goes on with those that need no decision.
    pub(crate) async fn resume_interrupted(&self) -> Result<ResumedSessions> {
        let state = self.state.clone();
        let allowed = Arc::new(move || {
            let is_ready = state.trusted() && state.provider.get().error.is_none();
            is_ready && state.config.get().sessions.auto_resume
        });
        resume_interrupted_sessions(&self.config(), self, self.pool.as_ref(), allowed).await
    }
}
