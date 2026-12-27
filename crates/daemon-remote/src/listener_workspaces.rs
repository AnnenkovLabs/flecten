//! `/api/workspaces`: a paired device opens a saved folder and works in it.

use std::sync::Arc;

use axum::extract::Request;
use axum::response::Response;
use fl_base::Result;
use fl_computers::Computers;
use fl_daemon_core::{
    ComputerRoutes, OpenWorkspace, ProblemCode, RemoteStream, Workspace, allow, json, not_found,
    refuse, workspace_action,
};
use fl_proto::Validate;
use fl_proto_services::atlas::ATLAS_PERSONAL_DIR;
use fl_proto_services::server::ProjectLocation;
use serde_json::json;

use crate::files::upload;
use crate::http::parse_body;
use crate::listener::{Authorized, Listener, projects};
use crate::listener_api::no_chain;
use crate::protocols::protocol;
use crate::storage::Kind;

fn away(location: Option<&ProjectLocation>) -> bool {
    matches!(location, Some(ProjectLocation::Computer(_)))
}

fn forbidden(message: &str) -> fl_base::Error {
    refuse(403, ProblemCode::ProjectForbidden, message)
}

fn open_input(value: serde_json::Value) -> std::result::Result<OpenWorkspace, fl_proto::Issue> {
    let mut input: OpenWorkspace = fl_proto::check::read(value)?;
    input.validate("")?;
    Ok(input)
}

impl Listener {
    /// A folder that an added computer lists, opened here to be worked on there.
    fn open_away(&self, kind: Option<Kind>, input: &OpenWorkspace) -> Result<Arc<Workspace>> {
        if kind == Some(Kind::Computer) {
            return Err(no_chain());
        }
        let unlisted = || forbidden("select a folder that computer lists");
        let Some(ProjectLocation::Computer(computer)) = &input.location else {
            return Err(unlisted());
        };
        let folder = (self.computers)()
            .map(|computers| computers.connections())
            .unwrap_or_default()
            .iter()
            .find(|connection| connection.id() == computer)
            .and_then(|connection| {
                let projects = connection.projects();
                projects
                    .into_iter()
                    .find(|project| project.path == input.cwd)
            })
            .ok_or_else(unlisted)?;
        let scratch = folder.project_root.is_none();
        if input
            .projectless
            .is_some_and(|projectless| projectless != scratch)
        {
            return Err(unlisted());
        }
        self.context.registry.open(json!({
            "cwd": input.cwd, "projectless": scratch, "location": computer,
        }))
    }

    fn open_saved(&self, input: &OpenWorkspace) -> Result<Arc<Workspace>> {
        let saved = projects(self, self.lines_home().as_deref())?;
        let project = saved
            .iter()
            .find(|project| project.path == input.cwd)
            .filter(|project| {
                input
                    .projectless
                    .is_none_or(|projectless| projectless == project.projectless)
            })
            .ok_or_else(|| forbidden("select a saved project"))?;
        // A client's location counts only for a saved project that itself lives somewhere.
        let placed = fl_base::paths::read_project_index(&self.storage.profile)?
            .projects
            .iter()
            .any(|entry| entry.path.to_string_lossy() == project.path && entry.location.is_some());
        let mut folder = json!({ "cwd": project.path, "projectless": project.projectless });
        if placed && let Some(location) = &input.location {
            folder["location"] = String::from(location.clone()).into();
        }
        self.context.registry.open(folder)
    }

    pub(crate) async fn workspaces(
        &self,
        request: Request,
        parts: &[&str],
        auth: Authorized,
    ) -> Result<Response> {
        let Authorized { device, renew, .. } = auth;
        let part = |at: usize| parts.get(at).copied().filter(|part| !part.is_empty());
        let registry = &self.context.registry;
        let Some(id) = part(3) else {
            allow(&request, &["GET", "POST"])?;
            if request.method() == "GET" {
                let mut workspaces = registry.list();
                // A computer that added this one sees nothing of the computers added here.
                if device.kind == Some(Kind::Computer) {
                    workspaces.retain(|workspace| !away(workspace.location.as_ref()));
                }
                return Ok(json(200, &json!({ "workspaces": workspaces })));
            }
            let input = parse_body(request, open_input).await?;
            let workspace = if away(input.location.as_ref()) {
                self.open_away(device.kind, &input)?
            } else {
                self.open_saved(&input)?
            };
            return Ok(json(200, &json!({ "workspace": workspace.info() })));
        };
        let workspace = registry
            .get(id)
            .ok_or_else(|| refuse(404, ProblemCode::WorkspaceNotFound, "no such workspace"))?;
        let action = part(4);
        let elsewhere = away(workspace.location());
        if elsewhere && device.kind == Some(Kind::Computer) {
            return Err(no_chain());
        }
        // Uploads and pictures of a folder elsewhere live on that computer.
        if elsewhere && matches!(action, Some("uploads" | "protocol")) {
            let computers: Arc<Computers> = (self.computers)().ok_or_else(not_found)?;
            let rest = parts[4..].join("/");
            return computers.proxy(&workspace, request, &rest).await;
        }
        if action == Some("protocol") {
            allow(&request, &["GET"])?;
            let scheme = part(5).unwrap_or_default();
            let rest = parts.get(6..).unwrap_or_default();
            let personal = self.storage.profile.join(ATLAS_PERSONAL_DIR);
            return protocol(request, workspace.cwd(), &personal, scheme, rest).await;
        }
        if part(5).is_some() {
            return Err(not_found());
        }
        if action == Some("uploads") {
            allow(&request, &["POST"])?;
            return upload(request, workspace.cwd()).await;
        }
        let stream = RemoteStream {
            id: device.id.clone(),
            cookie: renew,
            connect: self.connect_device(&device.id, device.layout),
        };
        let action = action.ok_or_else(not_found)?;
        workspace_action(&self.context, request, &workspace, action, Some(stream)).await
    }
}
