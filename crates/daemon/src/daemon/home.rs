//! Where Lines lives: on this computer, or on the server this computer is linked to.

use std::sync::{Arc, Weak};
use std::time::Duration;

use fl_base::json::JsonObject;
use fl_base::{Result, task};
use fl_daemon_core::{Workspace, workspace_id};
use fl_ports::CommandInput;
use fl_proto_services::server::ProjectLocation;
use serde_json::{Value, json};

use super::services::Services;

const LINES_TIMEOUT: Duration = Duration::from_secs(20);

impl Services {
    fn home_workspace(&self) -> Option<Arc<Workspace>> {
        let home = self.home.as_deref()?;
        self.registry().get(&workspace_id(home))
    }

    pub async fn open_home(&self) -> Result<()> {
        let Some(home) = &self.home else {
            return Ok(());
        };
        fl_base::fs::create_dir_durable(std::path::Path::new(home), Some(0o700))?;
        self.lines.set_sink(None);
        let workspace = self.registry().open(json!({ "cwd": home }))?;
        self.lines.start(workspace);
        Ok(())
    }

    pub async fn close_home(&self) -> Result<()> {
        self.lines.stop();
        if let Some(open) = self.home_workspace() {
            self.registry().close(open.id(), true).await?;
        }
        Ok(())
    }

    /// Lines of a linked computer run on the server: pause and close the local ones.
    pub async fn close_local_lines(&self) -> Result<()> {
        if let Some(open) = self.home_workspace()
            && let Err(error) = ask(&open, "lines.pause").await
        {
            (self.log)(&format!("could not pause local lines: {error}"));
        }
        self.close_home().await
    }

    /// The desktop's Lines is the server's home, reached through the link.
    pub fn open_link_home(self: &Arc<Self>) -> Result<()> {
        let Some(link) = self.link.get() else {
            return Ok(());
        };
        let Some(home) = link.home() else {
            return Ok(());
        };
        self.lines.stop();
        let this: Weak<Self> = Arc::downgrade(self);
        self.lines.set_sink(Some(Arc::new(move |event: Value| {
            if event["kind"] == "activity"
                && event["device"] == "desktop"
                && let Some(link) = this.upgrade().and_then(|this| this.link.get().cloned())
            {
                link.activity();
            }
        })));
        let folder = json!({ "cwd": home, "location": ProjectLocation::Server });
        self.lines.start(self.registry().open(folder)?);
        Ok(())
    }

    /// The link came up.
    pub fn link_online(self: &Arc<Self>) {
        let this = Arc::clone(self);
        task::spawn(
            "link online",
            Box::pin(async move {
                let done = async {
                    this.close_local_lines().await?;
                    this.open_link_home()
                };
                if let Err(error) = done.await {
                    (this.log)(&format!("link: {error}"));
                }
                for workspace in this.registry().remote() {
                    workspace.open();
                }
            }),
        );
    }

    /// Back from a server: its folders close and Lines run here again.
    pub async fn disconnect(self: &Arc<Self>) -> Result<()> {
        if let Some(link) = self.link.get() {
            link.disconnect().await?;
        }
        for workspace in self.registry().remote() {
            self.registry().close(workspace.id(), true).await?;
        }
        self.lines.stop();
        self.open_home().await?;
        if let Some(open) = self.home_workspace() {
            let _ = ask(&open, "lines.resume").await;
        }
        Ok(())
    }
}

async fn ask(workspace: &Arc<Workspace>, kind: &str) -> Result<String> {
    let command = CommandInput::new(kind, JsonObject::new());
    workspace.request(command, LINES_TIMEOUT, None).await
}
