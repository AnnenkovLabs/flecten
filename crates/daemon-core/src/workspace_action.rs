use std::sync::Arc;
use std::time::Duration;

use axum::extract::Request;
use axum::response::Response;
use fl_base::{BoxFuture, Result, hash};
use fl_ports::is_session_id;

use crate::command_check::{command_timeout, wire_command};
use crate::lines_workspace::LinesWorkspace;
use crate::problem::{ProblemCode, raw_json, refuse};
use crate::request::{allow, body, header, not_found, query};
use crate::socket::{SocketRequest, workspace_socket};
use crate::sse::event_stream;
use crate::web_socket::{upgrade, upgrade_required};
use crate::workspace::Workspace;
use crate::workspaces::WorkspaceRegistry;

/// What the actions on a workspace need, on every listener.
#[derive(Clone)]
pub struct WorkspaceContext {
    pub registry: Arc<WorkspaceRegistry>,
    pub epoch: String,
    /// For commands without a limit of their own.
    pub command_timeout: Duration,
    /// See `SSE_HEARTBEAT`.
    pub heartbeat: Duration,
    /// Set where the commands of Lines go to its home.
    pub lines: Option<Arc<dyn LinesWorkspace>>,
}

/// The connection of a paired device while one of its streams is open; dropping it ends that.
pub trait DeviceConnection: Send + Sync {
    /// The device showed or hid the app. Showing it counts as activity of the person.
    fn visible(&self, visible: bool);
    /// The device sent something, if only the answer to a ping.
    fn heard(&self) {}
}

/// Registers a stream of a device. The daemon calls the closure to close the stream.
pub type Connect = Box<dyn FnOnce(Box<dyn Fn() + Send + Sync>) -> Box<dyn DeviceConnection> + Send>;

/// A paired device that opens a stream.
pub struct RemoteStream {
    pub id: String,
    /// Renews the session of the device.
    pub cookie: Option<String>,
    pub connect: Connect,
}

/// `commands`, `events` and `socket` of a workspace, for this computer or for a paired device.
pub fn workspace_action<'a>(
    context: &'a WorkspaceContext,
    request: Request,
    workspace: &'a Arc<Workspace>,
    action: &'a str,
    remote: Option<RemoteStream>,
) -> BoxFuture<'a, Result<Response>> {
    Box::pin(async move {
        match action {
            "commands" => commands(context, request, workspace, remote.is_some()).await,
            "events" => events(context, &request, workspace, remote),
            "socket" => socket(context, request, workspace, remote).await,
            _ => Err(not_found()),
        }
    })
}

async fn commands(
    context: &WorkspaceContext,
    request: Request,
    workspace: &Arc<Workspace>,
    remote: bool,
) -> Result<Response> {
    allow(&request, &["POST"])?;
    let client = if remote {
        None
    } else {
        query(&request, "client")
    };
    let command = wire_command(body(request).await?)
        .map_err(|issue| refuse(422, ProblemCode::InvalidCommand, issue.message))?;
    let limit = command_timeout(command.kind(), context.command_timeout);
    Ok(raw_json(
        200,
        workspace.request(command, limit, client.as_deref()).await?,
    ))
}

fn events(
    context: &WorkspaceContext,
    request: &Request,
    workspace: &Arc<Workspace>,
    remote: Option<RemoteStream>,
) -> Result<Response> {
    allow(request, &["GET"])?;
    let after = header(request, "last-event-id").or_else(|| query(request, "after"));
    let client = query(request, "client").or_else(|| Some(remote.as_ref()?.id.clone()));
    if client
        .as_deref()
        .is_some_and(|client| !is_session_id(client))
    {
        return Err(refuse(
            422,
            ProblemCode::InvalidClient,
            "invalid stream client",
        ));
    }
    Ok(event_stream(
        workspace,
        &context.epoch,
        after.as_deref(),
        context.heartbeat,
        client,
        remote.map(|remote| remote.connect),
    ))
}

async fn socket(
    context: &WorkspaceContext,
    request: Request,
    workspace: &Arc<Workspace>,
    remote: Option<RemoteStream>,
) -> Result<Response> {
    allow(&request, &["GET"])?;
    if let Some(refusal) = upgrade_required(&request) {
        return Ok(refusal);
    }
    let client_id = query(&request, "client")
        .or_else(|| Some(remote.as_ref()?.id.clone()))
        .unwrap_or_else(|| format!("ws-{}", hash::uuid()));
    if !is_session_id(&client_id) {
        let message = "client must be letters, digits, _ or -";
        return Err(refuse(422, ProblemCode::InvalidClient, message));
    }
    let (cookie, connect) = match remote {
        Some(remote) => (remote.cookie, Some(remote.connect)),
        None => (None, None),
    };
    let open = workspace_socket(SocketRequest {
        workspace: Arc::clone(workspace),
        client_id,
        epoch: context.epoch.clone(),
        after: query(&request, "after"),
        connect,
        lines: context.lines.clone(),
    });
    Ok(upgrade(request, cookie, open).await)
}
