use std::sync::Arc;

use fl_base::{BoxFuture, Result};
use futures_util::future::join_all;

use super::WorkspaceRegistry;
use crate::problem::{ProblemCode, refuse};
use crate::schema::{OpenWorkspace, WorkspaceState};
use crate::workspace::Workspace;

/// How all workspaces agree to stop for a new daemon.
impl WorkspaceRegistry {
    /// Whether some runtime is at work.
    pub fn busy(&self) -> BoxFuture<'static, bool> {
        let checks = self
            .all()
            .iter()
            .map(Workspace::restartable)
            .collect::<Vec<_>>();
        Box::pin(async move {
            join_all(checks)
                .await
                .into_iter()
                .any(|check| !check.unwrap_or(false))
        })
    }

    /// Accepts commands again after `prepare_restart`.
    pub fn cancel_restart(&self) {
        self.lock().draining = false;
        for workspace in self.all() {
            workspace.cancel_restart();
        }
    }

    /// All workspaces agree to stop, or every workspace is released again. Gives the folders to open
    /// after the restart. Dropping the future does not release them, see `cancel_restart`.
    pub fn prepare_restart(&self) -> BoxFuture<'_, Result<Vec<OpenWorkspace>>> {
        Box::pin(self.agree())
    }

    async fn agree(&self) -> Result<Vec<OpenWorkspace>> {
        let all: Vec<_> = {
            let mut open = self.lock();
            if std::mem::replace(&mut open.draining, true) {
                return Err(refuse(
                    409,
                    ProblemCode::CommandRefused,
                    "restart in progress",
                ));
            }
            open.workspaces.values().cloned().collect()
        };
        let pids =
            |all: &[Arc<Workspace>]| all.iter().map(|one| one.info().pid).collect::<Vec<_>>();
        let initial = pids(&all);
        let checks = join_all(
            all.iter()
                .map(Workspace::prepare_restart)
                .collect::<Vec<_>>(),
        )
        .await;
        if checks.into_iter().any(|check| !check.unwrap_or(false)) || pids(&all) != initial {
            self.cancel_restart();
            let message = "wait for active workspaces to become idle";
            return Err(refuse(409, ProblemCode::CommandRefused, message));
        }
        let running = all.iter().filter(|workspace| {
            workspace.location().is_none() && workspace.info().state == WorkspaceState::Running
        });
        Ok(running
            .map(|workspace| OpenWorkspace {
                cwd: workspace.cwd().to_owned(),
                projectless: Some(workspace.projectless()),
                location: None,
            })
            .collect())
    }
}
