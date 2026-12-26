//! `/api/computer`: what a computer that added this one reaches.

use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::Request;
use axum::response::Response;
use fl_base::Result;
use fl_base::paths::add_project;
use fl_computers::{CloseFolder, MovesRoute, PortsContext, folders, moves_route, ports_route};
use fl_daemon_core::{
    Connect, MAX_COMMAND_BYTES, ProblemCode, allow, json, not_found, query, refuse,
    upgrade_limited, upgrade_required,
};
use serde::Deserialize;
use serde_json::json;

use crate::http::{invalid_remote, parse_body};
use crate::listener::{Authorized, Listener};
use crate::storage::{Kind, Layout};

#[derive(Deserialize)]
struct Folder {
    path: String,
}

fn valid_path(path: &str) -> bool {
    (1..=4096).contains(&path.chars().count())
}

fn folder(value: serde_json::Value) -> std::result::Result<Folder, fl_proto::Issue> {
    fl_base::json::from_value::<Folder>(value)
        .ok()
        .filter(|folder| valid_path(&folder.path))
        .ok_or_else(|| fl_proto::Issue {
            path: "path".into(),
            message: "Expected a path".into(),
        })
}

impl Listener {
    /// Registers a stream with the device, so revoking the device closes it.
    pub(crate) fn connect_device(&self, id: &str, layout: Option<Layout>) -> Connect {
        let devices = Arc::clone(&self.devices);
        let activity = Arc::clone(&self.activity);
        let id = id.to_owned();
        let kind = if layout == Some(Layout::Browser) {
            "browser"
        } else {
            "phone"
        };
        Box::new(move |close| devices.connect(&id, close, Arc::new(move || activity(kind))))
    }

    fn close_folder(&self) -> CloseFolder {
        let registry = Arc::clone(&self.context.registry);
        Arc::new(move |cwd: PathBuf| {
            let registry = Arc::clone(&registry);
            Box::pin(async move {
                let open = registry.list().into_iter().find(|entry| {
                    entry.location.is_none() && cwd.as_os_str() == entry.cwd.as_str()
                });
                if let Some(open) = open {
                    registry.close(&open.id, true).await?;
                }
                Ok(())
            })
        })
    }

    pub(crate) async fn computer(
        &self,
        request: Request,
        parts: &[&str],
        auth: Authorized,
    ) -> Result<Response> {
        let Authorized { device, renew, .. } = auth;
        if device.kind != Some(Kind::Computer) {
            let message = "a linked computer is required";
            return Err(refuse(401, ProblemCode::Unauthenticated, message));
        }
        let part = |at: usize| parts.get(at).copied().filter(|part| !part.is_empty());
        let (id, action, scheme) = (part(3), part(4), part(5));
        if parts.len() > 6 {
            return Err(not_found());
        }
        let owned = |part: Option<&str>| part.map(str::to_owned);
        let profile = self.storage.profile.clone();
        if id == Some("moves") {
            let presence = Arc::clone(&self.presence);
            let route = MovesRoute {
                profile,
                changed: Arc::new(move || presence.refresh()),
                close: self.close_folder(),
            };
            return moves_route(request, owned(action), owned(scheme), route).await;
        }
        if scheme.is_some() {
            return Err(not_found());
        }
        if id == Some("ports") {
            let context = PortsContext {
                profile,
                own: self.storage.config().port,
                cookie: renew,
                connect: self.connect_device(&device.id, device.layout),
            };
            return ports_route(request, owned(action), context).await;
        }
        if action.is_some() {
            return Err(not_found());
        }
        match id {
            Some("folders") => {
                allow(&request, &["GET"])?;
                let path = query(&request, "path");
                if path.as_deref().is_some_and(|path| !valid_path(path)) {
                    let message = "Cannot read the folder.";
                    return Err(refuse(422, ProblemCode::InvalidWorkspace, message));
                }
                let found = folders(path.map(PathBuf::from)).await?;
                Ok(json(
                    200,
                    &serde_json::to_value(found).map_err(|_| invalid_remote())?,
                ))
            }
            Some("projects") => {
                allow(&request, &["POST"])?;
                let asked = parse_body(request, folder).await?;
                let project = add_project(&profile, &PathBuf::from(asked.path)).map_err(|_| {
                    refuse(
                        422,
                        ProblemCode::InvalidWorkspace,
                        "Cannot remember the folder.",
                    )
                })?;
                self.presence.refresh();
                let added = json!({ "path": project.path, "name": project.name });
                Ok(json(200, &json!({ "project": added })))
            }
            Some(_) => Err(not_found()),
            None => {
                allow(&request, &["GET"])?;
                if let Some(refusal) = upgrade_required(&request) {
                    return Ok(refusal);
                }
                let open = self
                    .presence
                    .socket(self.connect_device(&device.id, device.layout));
                Ok(upgrade_limited(request, renew, MAX_COMMAND_BYTES, open).await)
            }
        }
    }
}
