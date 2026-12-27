//! Opens the chats of the pool.

use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};

use fl_app_config::config_secrets;
use fl_base::{BoxFuture, Error, Result, task};
use fl_config::HarnessConfig;
use fl_conversation::ChatOpener;
use fl_exec::sandbox::{SandboxManager, SandboxManagerOptions};
use fl_move::{assert_stays, moved_section};
use fl_ports::{LineSessions, SessionFactory, SessionHandle, SessionLogs};
use fl_proto_services::moves::MoveMarkState;
use fl_session_host::SessionStorage;

use super::AppService;
use super::host::Link;
use super::prompt::sections;
use crate::live::Live;
use crate::ports::code_symbols::SourceSymbols;

/// The chats of the app, which the pool opens and closes.
pub(crate) struct ChatFactory {
    pub link: Link,
    pub config: Live<Arc<HarnessConfig>>,
    pub logs: Arc<SessionStorage>,
}

impl SessionFactory for ChatFactory {
    fn create(
        &self,
        session_id: Option<String>,
    ) -> BoxFuture<'static, Result<Arc<dyn SessionHandle>>> {
        let link = self.link.clone();
        Box::pin(async move {
            let app = link.need()?;
            app.opener(session_id.clone())
                .open(session_id.as_deref())
                .await
        })
    }

    fn max_active(&self) -> usize {
        usize::try_from(self.config.get().sessions.max_concurrent).unwrap_or(usize::MAX)
    }

    fn before_run(&self, session_id: Option<String>) -> BoxFuture<'static, Result<()>> {
        let link = self.link.clone();
        Box::pin(async move {
            let app = link.need()?;
            app.servers().settled().await;
            // The prompt and the tools of a line are its own.
            if app.lines.is_some() {
                return Ok(());
            }
            app.refresh(false, session_id).await?;
            let refresh = app.state.dictionary.refresh();
            // Old entries stay until the public ones can be loaded again.
            task::spawn("dictionary", Box::pin(async move { drop(refresh.await) }));
            Ok(())
        })
    }

    fn on_evict(&self, session_id: String) -> BoxFuture<'static, ()> {
        let (logs, link) = (self.logs.clone(), self.link.clone());
        Box::pin(async move {
            let browser = async {
                if let Ok(app) = link.need() {
                    app.browser.close(&session_id).await;
                }
            };
            // A journal that cannot be closed now is closed with all others at the end.
            drop(tokio::join!(logs.close(&session_id), browser));
        })
    }

    fn secrets(&self) -> Vec<String> {
        config_secrets(&self.config.get())
    }
}

impl AppService {
    fn opener(self: &Arc<Self>, id: Option<String>) -> Arc<ChatOpener> {
        let state = &self.state;
        let (config, caps) = (state.config.clone(), state.caps.clone());
        let (options, extensions) = (state.clone(), self.extensions.clone());
        let modules = state.modules.clone();
        let app: Weak<Self> = Arc::downgrade(self);
        Arc::new(ChatOpener {
            lines: self
                .lines
                .as_ref()
                .map(|home| home.runtime.clone() as Arc<dyn LineSessions>),
            logs: state.logs.clone(),
            models: state.models.clone(),
            options: Arc::new(move |id| options.options(id)),
            twin: Some(self.twin.clone()),
            project_root: state.project_root.clone(),
            stability: state.stability.clone(),
            config: Arc::new(move || caps.config(config.get(), id.as_deref())),
            sections: Arc::new(move || sections(&extensions.get())),
            repo_map: Arc::new(move || {
                app.upgrade()
                    .is_some_and(|app| app.repo_map_ready.load(Ordering::Acquire))
            }),
            symbols: Some(Arc::new(SourceSymbols)),
            sandboxes: self.sandboxes.clone(),
            assert_stays: Arc::new(|cwd, id| {
                assert_stays(cwd, id, &[MoveMarkState::Leaving, MoveMarkState::Left])?;
                assert_copy_there(cwd, id)
            }),
            moved_notice: Arc::new(moved_section),
            make_provider: state.make.clone(),
            read_tool: state.read_tool.clone(),
            module_inspection: Arc::new(move || Some(modules.runtime().inspection_tool())),
            parts: self.parts.clone(),
        })
    }
}

/// A chat whose copy of the project was deleted takes no turns: they would go to the project.
fn assert_copy_there(project: &Path, session_id: &str) -> Result<()> {
    let manager = SandboxManager::new(SandboxManagerOptions {
        project: project.to_owned(),
        ..SandboxManagerOptions::default()
    });
    let Some(lost) = manager.lost(session_id) else {
        return Ok(());
    };
    Err(Error::invalid(format!(
        "The copy this chat works in is gone: {}. Remove it in the list of copies to go on in the project folder.",
        lost.path
    )))
}
