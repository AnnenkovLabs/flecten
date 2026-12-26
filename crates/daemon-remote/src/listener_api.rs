//! The routes of a paired device about itself, and the dispatch to the other routes.

use axum::extract::Request;
use axum::response::Response;
use fl_base::Result;
use fl_daemon_core::{ProblemCode, allow, json, not_found, refuse, upgrade_limited};
use fl_proto_services::remote::{
    RemoteAnswer, RemoteDaemon, RemotePushSubscription, RemoteSession,
};
use serde_json::json;

use crate::devices::cookie;
use crate::http::{parse_record, set_cookie};
use crate::listener::{Authorized, Listener, projects};
use crate::storage::Kind;

/// What a computer may send over its link: a relayed message can carry a whole chat.
const LINK_FRAME_BYTES: usize = 16 * 1024 * 1024;

pub(crate) fn no_chain() -> fl_base::Error {
    refuse(
        403,
        ProblemCode::ProjectForbidden,
        "added computers do not chain",
    )
}

fn ok() -> Response {
    json(200, &json!({ "ok": true }))
}

impl Listener {
    /// The home of Lines among the open workspaces.
    pub(crate) fn lines_home(&self) -> Option<String> {
        self.context
            .registry
            .list()
            .into_iter()
            .find(|workspace| workspace.lines)
            .map(|workspace| workspace.cwd)
    }

    /// `parts` is the path split at `/`, its first element empty.
    pub(crate) async fn api(
        &self,
        request: Request,
        parts: &[&str],
        auth: Authorized,
    ) -> Result<Response> {
        let device = &auth.device;
        let id = parts.get(3).copied().filter(|id| !id.is_empty());
        match parts.get(2).copied().unwrap_or_default() {
            "session" => {
                allow(&request, &["GET"])?;
                let hello = (self.hello)();
                let session = RemoteSession {
                    device: self.devices.describe(device, Some(&device.id)),
                    daemon: RemoteDaemon {
                        version: hello.version,
                        protocol_version: hello.protocol_version.into(),
                        epoch: hello.epoch,
                    },
                    vapid_public_key: self.storage.secrets().vapid.map(|keys| keys.public_key),
                };
                Ok(json(200, &json!(session)))
            }
            "share" if parts.len() == 3 => {
                let connect = self.connect_device(&device.id, device.layout);
                self.share.upgrade(request, auth.renew, connect).await
            }
            "devices" => match id {
                None => {
                    allow(&request, &["GET"])?;
                    let devices = self.devices.list(Some(&device.id));
                    Ok(json(200, &json!({ "devices": devices })))
                }
                Some(id) => {
                    allow(&request, &["DELETE"])?;
                    self.devices.revoke(id).await?;
                    Ok(ok())
                }
            },
            "logout" => {
                allow(&request, &["POST"])?;
                self.devices.revoke(&device.id).await?;
                let mut response = ok();
                set_cookie(&mut response, &cookie("", auth.secure));
                Ok(response)
            }
            "push" => {
                allow(&request, &["PUT", "DELETE"])?;
                let subscription = if request.method() == "PUT" {
                    Some(parse_record::<RemotePushSubscription>(request).await?)
                } else {
                    None
                };
                self.devices.push(&device.id, subscription).await?;
                Ok(ok())
            }
            "link" => {
                allow(&request, &["GET"])?;
                let hub = self
                    .link
                    .as_ref()
                    .filter(|_| device.kind == Some(Kind::Computer));
                let Some(hub) = hub else {
                    let message = "a linked computer is required";
                    return Err(refuse(401, ProblemCode::Unauthenticated, message));
                };
                let open = hub.socket(device.id.clone());
                Ok(upgrade_limited(request, auth.renew, LINK_FRAME_BYTES, open).await)
            }
            "computer" => self.computer(request, parts, auth).await,
            "answer" => {
                allow(&request, &["POST"])?;
                if device.kind == Some(Kind::Computer) {
                    return Err(no_chain());
                }
                let input = parse_record::<RemoteAnswer>(request).await?;
                self.notifications
                    .approvals
                    .answer(&self.context.registry, &input)
                    .await?;
                Ok(ok())
            }
            "projects" => {
                allow(&request, &["GET"])?;
                let home = self.lines_home();
                let mut list = json!(projects(self, home.as_deref())?);
                if home.is_some() {
                    list[0]["lines"] = true.into();
                }
                Ok(json(200, &json!({ "projects": list })))
            }
            "workspaces" => self.workspaces(request, parts, auth).await,
            _ => Err(not_found()),
        }
    }
}
