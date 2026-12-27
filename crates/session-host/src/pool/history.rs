//! Closing a session to change its history, with a run that takes the place of the old one.

use std::sync::Arc;

use fl_base::{BoxFuture, Error, Result};
use fl_events::RunResult;
use fl_events::command::RunCommand;
use fl_ports::{CommandReply, HistoryHold};

use super::Inner;
use super::guards::{Editing, LiveRun};
use super::routing::history_changes;

struct Hold(Editing);

impl Inner {
    pub(super) fn hold_history(
        self: &Arc<Self>,
        session_id: String,
    ) -> BoxFuture<'static, Result<Box<dyn HistoryHold>>> {
        let editing = {
            let mut sessions = self.lock();
            sessions.touch(&session_id);
            let free = sessions.editing.insert(session_id.clone());
            free.then(|| Editing {
                pool: Arc::clone(self),
                session: session_id.clone(),
                reopens: false,
            })
        };
        let pool = Arc::clone(self);
        Box::pin(async move {
            let mut editing = editing.ok_or_else(history_changes)?;
            let hosted = pool.open(&session_id).await?;
            let peek = hosted.handle.peek();
            if hosted.handle.is_busy() || peek.queue > 0 || peek.jobs > 0 || peek.approvals > 0 {
                return Err(Error::invalid(
                    "Finish or stop the current work and clear queued messages before editing history",
                ));
            }
            hosted.handle.flush().await?;
            editing.reopens = pool.end(&session_id, true).await?;
            Ok(Box::new(Hold(editing)) as Box<dyn HistoryHold>)
        })
    }
}

impl HistoryHold for Hold {
    fn run(&self, command: RunCommand) -> BoxFuture<'static, Result<Option<RunResult>>> {
        let pool = Arc::clone(&self.0.pool);
        let live = LiveRun::new(&pool);
        Box::pin(async move {
            let _live = live;
            Ok(CommandReply::into_run(pool.run(command, true).await?))
        })
    }
}
