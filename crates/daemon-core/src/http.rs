use std::sync::Arc;

use axum::extract::Request;
use axum::response::Response;
use fl_base::json::JsonObject;
use fl_base::{BoxFuture, Result, abortable};
use serde_json::{Value, json as value};

use crate::auth::RequestGuard;
use crate::problem::{ProblemCode, json, problem_of, refuse};
use crate::request::{allow, body, client_gone, not_found, path};
use crate::schema::DaemonHello;
use crate::server::FetchHandler;
use crate::workspace::Workspace;
use crate::workspace_action::{WorkspaceContext, workspace_action};

/// Answers a part of the API that only the whole daemon knows. Gets the path without empty parts,
/// from `v1` on.
pub type Routes =
    Arc<dyn Fn(Request, Vec<String>) -> BoxFuture<'static, Result<Response>> + Send + Sync>;

/// Uploads and protocol requests of folders on other computers, and commands to their chats.
pub trait ComputerRoutes: Send + Sync {
    /// `rest` is the path after the workspace, as it was written.
    fn proxy(
        &self,
        workspace: &Arc<Workspace>,
        request: Request,
        rest: &str,
    ) -> BoxFuture<'static, Result<Response>>;
    /// Dropped when the client goes away.
    fn led(&self, input: Value) -> BoxFuture<'static, Result<JsonObject>>;
}

/// What the loopback API of a daemon is made of.
pub struct GatewayContext {
    pub guard: RequestGuard,
    pub workspaces: WorkspaceContext,
    pub flamewake: Option<Routes>,
    pub remote: Option<Routes>,
    /// `/v1/server/*` and `/v1/link/*`: what only the daemon of a server or a linked computer knows.
    pub server: Option<Routes>,
    pub computers: Option<Arc<dyn ComputerRoutes>>,
    pub hello: Arc<dyn Fn() -> DaemonHello + Send + Sync>,
    /// True once shutdown began: no new work is accepted.
    pub stopping: Arc<dyn Fn() -> bool + Send + Sync>,
    pub shutdown: Arc<dyn Fn() + Send + Sync>,
    pub restart: Option<Arc<dyn Fn() -> BoxFuture<'static, Result<()>> + Send + Sync>>,
}

/// The one HTTP surface of the daemon. Every request is authenticated before it is routed; commands,
/// events and sockets of a workspace carry the same JSON documents the sidecar pipe carries, so the
/// three transports cannot drift apart.
pub fn fetch_handler(context: GatewayContext) -> FetchHandler {
    let context = Arc::new(context);
    Arc::new(move |request| {
        if let Some(refusal) = context.guard.check(&request) {
            return Box::pin(std::future::ready(refusal));
        }
        let context = Arc::clone(&context);
        Box::pin(async move {
            route(&context, request)
                .await
                .unwrap_or_else(|error| problem_of(&error))
        })
    })
}

fn stopping(context: &GatewayContext) -> Result<()> {
    match (context.stopping)() {
        true => Err(refuse(
            503,
            ProblemCode::ShuttingDown,
            "the daemon is stopping",
        )),
        false => Ok(()),
    }
}

async fn route(context: &GatewayContext, request: Request) -> Result<Response> {
    let path = path(&request)?;
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    let forward = |routes: &Routes, request| {
        routes(
            request,
            parts.iter().map(|part| (*part).to_owned()).collect(),
        )
    };
    let &["v1", resource, ref rest @ ..] = parts.as_slice() else {
        return Err(not_found());
    };
    let deep = resource == "workspaces" && rest.get(1) == Some(&"protocol");
    if rest.len() > 2 && !deep {
        return Err(not_found());
    }
    match (resource, rest) {
        ("remote", _) if let Some(remote) = &context.remote => {
            return forward(remote, request).await;
        }
        ("server" | "link", _) if let Some(server) = &context.server => {
            return forward(server, request).await;
        }
        ("computers", ["led", ..]) if let Some(computers) = &context.computers => {
            allow(&request, &["POST"])?;
            let gone = client_gone(&request);
            let input = body(request).await?;
            let answer = abortable(computers.led(input), &gone).await?;
            return Ok(json(200, &Value::Object(answer)));
        }
        ("hello", []) => {
            allow(&request, &["GET"])?;
            return Ok(json(200, &value!((context.hello)())));
        }
        ("shutdown", []) => {
            allow(&request, &["POST"])?;
            stopping(context)?;
            (context.shutdown)();
            return Ok(json(202, &value!({ "ok": true })));
        }
        ("restart", []) if let Some(restart) = &context.restart => {
            allow(&request, &["POST"])?;
            restart().await?;
            return Ok(json(202, &value!({ "ok": true })));
        }
        ("flamewake", _) if let Some(flamewake) = &context.flamewake => {
            return forward(flamewake, request).await;
        }
        ("workspaces", _) => stopping(context)?,
        _ => return Err(not_found()),
    }
    let registry = &context.workspaces.registry;
    let Some((id, rest)) = rest.split_first() else {
        allow(&request, &["GET", "POST"])?;
        if request.method() == "GET" {
            return Ok(json(200, &value!({ "workspaces": registry.list() })));
        }
        let workspace = registry.open(body(request).await?)?;
        return Ok(json(200, &value!({ "workspace": workspace.info() })));
    };
    let Some(workspace) = registry.get(id) else {
        return Err(refuse(
            404,
            ProblemCode::WorkspaceNotFound,
            "no such workspace",
        ));
    };
    match rest.first().copied() {
        None => {
            allow(&request, &["DELETE"])?;
            registry.close(workspace.id(), false).await?;
            Ok(json(200, &value!({ "ok": true })))
        }
        Some("uploads" | "protocol") => {
            let Some(computers) = &context.computers else {
                return Err(not_found());
            };
            let rest = path.splitn(5, '/').nth(4).unwrap_or_default();
            computers.proxy(&workspace, request, rest).await
        }
        Some(action) => {
            workspace_action(&context.workspaces, request, &workspace, action, None).await
        }
    }
}
