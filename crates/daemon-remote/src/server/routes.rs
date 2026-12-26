//! `/v1/server/*` and `/v1/link/*` of the loopback API: how the runtimes, the CLI and Lines reach
//! what only the daemon knows. The bearer token guards them like the rest of `/v1`.

use std::sync::Arc;

use axum::extract::Request;
use axum::response::Response;
use fl_base::json::JsonObject;
use fl_base::{BoxFuture, Error, Result};
use fl_daemon_core::{ProblemCode, Routes, allow, body, json, not_found, refuse, refused};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::host::ServerHost;
use super::hub::LinkHub;
use super::link_client::LinkClient;

/// Server mode: this daemon is a server.
type Server = (
    Arc<ServerHost>,
    Arc<dyn Fn() -> Option<Arc<LinkHub>> + Send + Sync>,
);

/// Desktop mode: this daemon links to a server.
#[derive(Clone)]
pub struct LinkRoutes {
    pub client: Arc<LinkClient>,
    /// Moves the lines to the server.
    pub migrate: Arc<dyn Fn() -> BoxFuture<'static, Result<()>> + Send + Sync>,
    pub connect: Arc<dyn Fn(String, String) -> BoxFuture<'static, Result<()>> + Send + Sync>,
    pub disconnect: Arc<dyn Fn() -> BoxFuture<'static, Result<()>> + Send + Sync>,
}

pub struct ServerRoutesOptions {
    pub server: Option<Server>,
    pub link: Option<LinkRoutes>,
}

fn invalid() -> Error {
    refuse(422, ProblemCode::InvalidCommand, "invalid request body")
}

fn refusal(message: impl Into<String>) -> Error {
    refuse(409, ProblemCode::CommandRefused, message)
}

/// The keys of a JSON body.
async fn fields(request: Request) -> Result<JsonObject> {
    match body(request).await? {
        Value::Object(fields) => Ok(fields),
        _ => Err(invalid()),
    }
}

fn take<T: DeserializeOwned>(fields: &mut JsonObject, key: &str) -> Result<T> {
    let value = fields.shift_remove(key).ok_or_else(invalid)?;
    fl_base::json::from_value(value).map_err(|_| invalid())
}

fn reply(value: &impl serde::Serialize) -> Result<Response> {
    let value = serde_json::to_value(value).map_err(|_| Error::internal("cannot serialize"))?;
    Ok(json(200, &value))
}

async fn server(
    options: &ServerRoutesOptions,
    request: Request,
    action: Option<&str>,
) -> Result<Response> {
    let server = options.server.as_ref();
    let hub = || server.and_then(|(_, hub)| hub());
    if action.is_none() && request.method() == "GET" {
        let (host, _) = server.ok_or_else(not_found)?;
        return reply(&host.state().await?);
    }
    if action == Some("computers") {
        allow(&request, &["GET"])?;
        let hub = hub().ok_or_else(not_found)?;
        return Ok(json(200, &json!({ "computers": hub.computers() })));
    }
    allow(&request, &["POST"])?;
    if action == Some("calls") {
        let hub = hub().ok_or_else(not_found)?;
        let mut input = fields(request).await?;
        let project: String = take(&mut input, "project")?;
        let command: JsonObject = take(&mut input, "command")?;
        return reply(&hub.call(project, command).await?);
    }
    if action != Some("command") {
        return Err(not_found());
    }
    let mut input = fields(request).await?;
    let command: JsonObject = take(&mut input, "command")?;
    let own = command
        .get("type")
        .and_then(Value::as_str)
        .is_some_and(|kind| kind.starts_with("server."));
    if let Some((host, _)) = server
        && own
    {
        let value = host.run(Value::Object(command)).await?;
        return Ok(json(200, &json!({ "value": value })));
    }
    match options.link.as_ref().filter(|link| link.client.linked()) {
        Some(link) => {
            let value = link.client.forward(command, None).await?;
            Ok(json(200, &json!({ "value": value })))
        }
        None => Err(refusal("This computer is not linked to a server.")),
    }
}

async fn link(link: &LinkRoutes, request: Request, action: Option<&str>) -> Result<Response> {
    let client = &link.client;
    match action {
        None => {
            allow(&request, &["GET", "POST", "DELETE"])?;
            if request.method() == "POST" {
                let mut input = fields(request).await?;
                let url = take(&mut input, "url")?;
                let code = take(&mut input, "code")?;
                (link.connect)(url, code).await?;
            } else if request.method() == "DELETE" {
                (link.disconnect)().await?;
            }
        }
        Some("projects") => {
            allow(&request, &["GET"])?;
            if client.online() {
                client.list_projects().await?;
            }
            return Ok(json(
                200,
                &json!({
                    "linked": client.linked(),
                    "online": client.online(),
                    "projects": client.projects(),
                }),
            ));
        }
        Some("shared") => {
            allow(&request, &["PUT"])?;
            let mut input = fields(request).await?;
            client.share(take(&mut input, "paths")?).await?;
        }
        Some("migrate") => {
            allow(&request, &["POST"])?;
            (link.migrate)().await?;
        }
        Some(_) => return Err(not_found()),
    }
    reply(&client.state())
}

/// The handler of `/v1/server/*` and `/v1/link/*`.
pub fn server_routes(options: ServerRoutesOptions) -> Routes {
    let options = Arc::new(options);
    Arc::new(move |request: Request, parts: Vec<String>| {
        let options = Arc::clone(&options);
        Box::pin(async move {
            let resource = parts.get(1).map(String::as_str);
            let action = parts.get(2).map(String::as_str);
            let answered = if resource == Some("server") {
                server(&options, request, action).await
            } else {
                match &options.link {
                    Some(routes) => link(routes, request, action).await,
                    None => Err(not_found()),
                }
            };
            // Every other failure is the refusal of this command.
            answered.map_err(|error| match refused(&error) {
                Some(_) => error,
                None => refusal(error.message),
            })
        })
    })
}
