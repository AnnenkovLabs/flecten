//! The folders of this computer, for its own windows and for a computer that added it.

use std::sync::Arc;

use fl_base::json::JsonObject;
use fl_base::{BoxFuture, Result};
use fl_ports::{SavedProjects, ServerProjects, with_linked_projects};
use fl_proto_services::computers::ComputerProject;
use serde_json::Value;

/// This computer's own `projects.list`, as a runtime here would answer it.
pub fn local_projects(
    saved: Arc<dyn SavedProjects>,
    server: Option<Arc<dyn ServerProjects>>,
    lines: bool,
) -> Arc<dyn Fn() -> BoxFuture<'static, Result<Vec<JsonObject>>> + Send + Sync> {
    Arc::new(move || {
        let saved = Arc::clone(&saved);
        let server = server.clone();
        Box::pin(async move {
            let linked = match server {
                Some(server) => server.list().await,
                None => None,
            };
            let local = saved.list(lines && linked.is_none()).await?;
            Ok(with_linked_projects(local, linked))
        })
    })
}

/// The folders of this computer as a computer that added it sees them. `server`: this daemon is a
/// server, which offers its own folders.
pub fn peer_projects(
    saved: Arc<dyn SavedProjects>,
    server: bool,
) -> Arc<dyn Fn() -> BoxFuture<'static, Result<Vec<ComputerProject>>> + Send + Sync> {
    Arc::new(move || {
        let listed = saved.list(false);
        Box::pin(async move {
            listed
                .await?
                .into_iter()
                // Folders of a linked server are the server's to offer.
                .filter(|project| {
                    server || project.get("location").and_then(Value::as_str) != Some("server")
                })
                .map(|mut project| {
                    // Whatever the folder is to this computer, to the other one it lives here.
                    project.shift_remove("location");
                    Ok(ComputerProject::parse(Value::Object(project))?)
                })
                .collect()
        })
    })
}
