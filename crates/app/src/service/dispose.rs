//! The end of a project: first stops what starts work, then the chats, then waits for every write.

use std::sync::PoisonError;

use fl_base::{BoxFuture, Result};
use fl_provider_runtime::chatgpt_pool;

use super::AppService;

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
                tokio::join!(source.git.dispose(), source.pulls.dispose());
            }
        };
        let led = async {
            if let Some(led) = &self.led {
                led.dispose().await;
            }
        };
        tokio::join!(
            self.review.dispose(),
            self.small_tasks.dispose(),
            state.skills.dispose(),
            self.provider_refresh.dispose(),
            self.saved.settled(),
            self.browser.dispose(),
            source,
            led,
        );
        self.atlas.close();
        self.voice.dispose();
        self.vr.dispose();
        chatgpt_pool().cancel_login();
        state.servers.close();
        tokio::join!(
            self.twin.dispose(),
            state.terminal.dispose(),
            self.pool.dispose()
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
            state.models.settled(),
            self.writes.settled(),
            state.shell.settled(),
            pruned,
        );
        state.logs.close_all().await?;
        state.modules.runtime().dispose().await;
        self.providers.clear_drafts();
        self.extensions.get().dispose().await;
        self.diagnostics.flush().await;
        // The listener holds the parts it feeds.
        self.events
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        Ok(())
    }
}
