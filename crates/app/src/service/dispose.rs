//! The end of a project: first stops what starts work, then the chats, then waits for every write.

use std::sync::PoisonError;

use fl_base::{BoxFuture, Result};
use fl_provider_runtime::chatgpt_pool;

use super::AppService;

pub(crate) fn mark(what: &str) {
    use std::io::Write;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() % 1_000_000;
    let path = std::env::temp_dir().join(format!("flecten-end-{}.log", std::process::id()));
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{} {now} {what} {}", std::process::id(), std::env::var("FLECTEN_CWD").unwrap_or_default());
    }
}
async fn marked<F: Future>(what: &str, work: F) -> F::Output {
    let done = work.await;
    mark(what);
    done
}

impl AppService {
    /// Ends everything in order. A step that fails leaves the later ones undone.
    pub fn dispose(&self) -> BoxFuture<'_, Result<()>> {
        Box::pin(self.end())
    }

    async fn end(&self) -> Result<()> {
        let state = &self.state;
        if let Some(home) = &self.lines {
            home.runtime.stop().await?;
        }
        let source = async {
            if let Some(source) = &self.source {
                tokio::join!(marked("git", source.git.dispose()), marked("pulls", source.pulls.dispose()));
            }
        };
        let led = async {
            if let Some(led) = &self.led {
                led.dispose().await;
            }
        };
        tokio::join!(
            marked("self.review.dispose()", self.review.dispose()),
            marked("self.small_tasks.dispose()", self.small_tasks.dispose()),
            marked("state.skills.dispose()", state.skills.dispose()),
            marked("self.provider_refresh.dispose()", self.provider_refresh.dispose()),
            marked("self.saved.settled()", self.saved.settled()),
            marked("self.browser.dispose()", self.browser.dispose()),
            marked("source", source),
            marked("led", led),
        );
        self.atlas.close();
        self.voice.dispose();
        self.vr.dispose();
        chatgpt_pool().cancel_login();
        state.servers.close();
        tokio::join!(
            marked("self.twin.dispose()", self.twin.dispose()),
            marked("state.terminal.dispose()", state.terminal.dispose()),
            marked("self.pool.dispose()", self.pool.dispose())
        );
        let pruning = self
            .pruning
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        let pruned = async {
            if let Some(pruning) = pruning {
                drop(pruning.await);
            }
        };
        tokio::join!(
            marked("state.models.settled()", state.models.settled()),
            marked("self.writes.settled()", self.writes.settled()),
            marked("state.shell.settled()", state.shell.settled()),
            marked("pruned", pruned),
        );
        mark("logs");
        state.logs.close_all().await?;
        state.modules.runtime().dispose().await;
        self.providers.clear_drafts();
        mark("extensions");
        self.extensions.get().dispose().await;
        mark("diagnostics");
        self.diagnostics.flush().await;
        // The listener holds the parts it feeds.
        self.events
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        Ok(())
    }
}
