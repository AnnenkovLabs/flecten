//! The channel as the lines and the app see it.

use crate::hub::{Bases, Hub};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::{Abort, BoxFuture, Result, task, time};
use fl_lines::LinesRuntime;
use fl_ports::{GitHubChannel, Tool};
use fl_proto::task_progress::TaskProgress;
use fl_proto_services::lines::LinesGitHubState;

use crate::app::GitHubApp;
use crate::lock;
use crate::tool::GitHubTool;

/// The GitHub channel of the lines.
#[derive(Clone)]
pub struct GitHub(pub(crate) Arc<Hub>);

impl GitHub {
    /// Reads what was saved. Pass the result to `LinesRuntime::connect_github`.
    pub fn new(home: &Arc<LinesRuntime>) -> Result<Self> {
        Self::with_bases(home, Bases::default())
    }

    /// `new` against another GitHub.
    pub fn with_bases(home: &Arc<LinesRuntime>, bases: Bases) -> Result<Self> {
        let cwd = &home.options.cwd;
        let profile = cwd.parent().unwrap_or(cwd).to_owned();
        Ok(Self(Arc::new(Hub {
            home: Arc::downgrade(home),
            app: GitHubApp::new(home.files.clone(), profile, bases.api)?,
            git: bases.git,
            progress: Mutex::default(),
            owners: Mutex::default(),
            claimed: Mutex::default(),
            read_heads: Mutex::default(),
            failed: Mutex::default(),
            permissions: Mutex::default(),
            comment_writes: Default::default(),
            polling: Mutex::default(),
            polled: AtomicI64::new(0),
        })))
    }

    /// Looks for news now, without waiting for the schedule.
    pub fn poll(&self) -> BoxFuture<'static, Result<()>> {
        let hub = self.0.clone();
        Box::pin(async move { hub.cycle().await })
    }
}

impl GitHubChannel for GitHub {
    fn init(&self) -> BoxFuture<'static, Result<()>> {
        let hub = self.0.clone();
        Box::pin(async move { hub.app.init().await })
    }

    fn start(&self) {
        let stop = Abort::new();
        if let Some(old) = lock(&self.0.polling).replace(stop.clone()) {
            old.cancel();
        }
        let hub = self.0.clone();
        task::spawn(
            "lines.github.poll",
            Box::pin(async move {
                while stop.sleep(Duration::from_secs(60)).await.is_ok() {
                    let Ok(home) = hub.home() else { return };
                    let hub = hub.clone();
                    home.background(Box::pin(async move { hub.tick().await }));
                }
            }),
        );
    }

    fn stop(&self) {
        if let Some(polling) = lock(&self.0.polling).take() {
            polling.cancel();
        }
        self.0.app.stop();
    }

    fn state(&self) -> BoxFuture<'static, Result<LinesGitHubState>> {
        let hub = self.0.clone();
        Box::pin(async move { hub.state().await })
    }

    fn deliver(&self, id: &str, event: &str, body: &str) -> BoxFuture<'static, Result<()>> {
        let hub = self.0.clone();
        let (id, event, body) = (id.to_owned(), event.to_owned(), body.to_owned());
        Box::pin(async move { hub.deliver(&id, &event, &body).await })
    }

    fn bind(
        &self,
        line_id: &str,
        project: &str,
        session_id: &str,
    ) -> BoxFuture<'static, Result<()>> {
        let hub = self.0.clone();
        let (line, project, session) = (
            line_id.to_owned(),
            project.to_owned(),
            session_id.to_owned(),
        );
        Box::pin(async move { hub.bind(&line, &project, &session).await })
    }

    fn update_progress(
        &self,
        project: &str,
        session_id: &str,
        progress: TaskProgress,
    ) -> BoxFuture<'static, Result<()>> {
        let hub = self.0.clone();
        let (project, session) = (project.to_owned(), session_id.to_owned());
        Box::pin(async move { hub.update_progress(&project, &session, progress).await })
    }

    fn move_progress(&self, project: &str, from: &str, to: &str) {
        if !self.0.move_bind(project, from, to) {
            return;
        }
        if let Ok(home) = self.0.home() {
            home.background(self.0.app.store.save());
        }
    }

    fn tool(&self, line_id: &str, read_only: bool) -> Arc<dyn Tool> {
        Arc::new(GitHubTool::new(
            self.0.clone(),
            line_id.to_owned(),
            read_only,
        ))
    }
}

impl Hub {
    /// Looks only when due: every minute, or every 15 on a server that gets webhooks.
    async fn tick(self: Arc<Self>) -> Result<()> {
        let every = if self.app.hook().is_some() { 15 } else { 1 } * 60_000;
        if time::now_ms() - self.polled.load(Ordering::SeqCst) < every - 1000 {
            return Ok(());
        }
        self.polled.store(time::now_ms(), Ordering::SeqCst);
        self.cycle().await
    }
}
