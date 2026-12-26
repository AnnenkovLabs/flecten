//! The workspace as the move of a chat between computers sees it.

use std::path::PathBuf;
use std::sync::Arc;

use fl_base::{BoxFuture, Result};
use fl_ports::{MoveHost, SessionLogs as _};

use crate::service::AppService;

pub(super) struct Workspace(pub Arc<AppService>);

impl MoveHost for Workspace {
    fn cwd(&self) -> PathBuf {
        self.0.cwd().to_owned()
    }

    fn trusted(&self) -> bool {
        self.0.state.trusted()
    }

    fn is_lines_home(&self) -> bool {
        self.0.lines.is_some()
    }

    fn is_working(&self, session_id: &str) -> bool {
        self.0.pool.busy(session_id)
    }

    fn release(&self, session_id: &str) -> BoxFuture<'static, Result<()>> {
        let (app, id) = (self.0.clone(), session_id.to_owned());
        Box::pin(async move {
            app.pool.flush(Some(id.clone())).await?;
            app.pool.close(id).await?;
            app.logs().indexed().await
        })
    }

    fn delete_session(&self, session_id: &str) -> BoxFuture<'static, Result<()>> {
        let (app, id) = (self.0.clone(), session_id.to_owned());
        Box::pin(async move { app.saved.delete(&id, true).await.map(drop) })
    }

    fn repository_of(&self, folder: PathBuf) -> BoxFuture<'static, Option<String>> {
        Box::pin(async move { fl_git::git::repository_of(&folder).await })
    }
}
