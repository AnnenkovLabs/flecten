use std::time::Duration;

use axum::body::Body;
use axum::http::Request;
use fl_base::json::{self, JsonObject};
use fl_base::strings::lossy;
use fl_base::{BoxFuture, Error, Result, codes, task};
use fl_ports::OnDrop;
use fl_proto_services::remote::{RemotePairing, RemoteState};
use hyper::body::Incoming;
use hyper::client::conn::http1;
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio::time::timeout;

use crate::event_reader::EventReader;
use crate::problem::{HTTP_ERROR, INVALID_REPLY, refuse_because};
use crate::schema::{DaemonHello, Problem, WorkspaceInfo, WorkspaceList, WorkspaceReply};

const REMOTE_TIMEOUT: Duration = Duration::from_secs(60);
const RESTART_TIMEOUT: Duration = Duration::from_secs(5);
const REMOTE: &str = "/v1/remote";

/// How another computer reaches this one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteComputer {
    pub port: u16,
    /// Pairs it; nothing when no code was asked for.
    pub code: Option<String>,
}

/// The HTTP side of the daemon API for command-line tools and tests. Dropping a call ends the
/// request.
#[derive(Clone)]
pub struct DaemonClient {
    /// `127.0.0.1:<port>`.
    host: String,
    token: String,
}

impl DaemonClient {
    /// A client for the daemon at `url`, such as `http://127.0.0.1:4000`.
    pub fn new(url: &str, token: &str) -> Self {
        let host = url
            .strip_prefix("http://")
            .unwrap_or(url)
            .trim_end_matches('/');
        Self {
            host: host.to_owned(),
            token: token.to_owned(),
        }
    }

    /// Who answers there.
    pub fn hello(&self) -> BoxFuture<'_, Result<DaemonHello>> {
        Box::pin(async move {
            Ok(DaemonHello::parse(
                self.json("GET", "/v1/hello", None).await?,
            )?)
        })
    }

    /// The open workspaces.
    pub fn workspaces(&self) -> BoxFuture<'_, Result<Vec<WorkspaceInfo>>> {
        Box::pin(async move {
            let reply = self.json("GET", "/v1/workspaces", None).await?;
            Ok(WorkspaceList::parse(reply)?.workspaces)
        })
    }

    /// Opens a folder of this computer.
    pub fn open<'a>(
        &'a self,
        cwd: &'a str,
        projectless: bool,
    ) -> BoxFuture<'a, Result<WorkspaceInfo>> {
        Box::pin(async move {
            let body = json!({ "cwd": cwd, "projectless": projectless });
            let reply = self.json("POST", "/v1/workspaces", Some(body)).await?;
            Ok(WorkspaceReply::parse(reply)?.workspace)
        })
    }

    /// Ends a workspace.
    pub fn close<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.json("DELETE", &format!("/v1/workspaces/{id}"), None)
                .await?;
            Ok(())
        })
    }

    /// Sends a command to a workspace and gives its `response`.
    pub fn send<'a>(
        &'a self,
        id: &'a str,
        command: JsonObject,
    ) -> BoxFuture<'a, Result<JsonObject>> {
        Box::pin(async move {
            let path = format!("/v1/workspaces/{id}/commands");
            match self
                .json("POST", &path, Some(Value::Object(command)))
                .await?
            {
                Value::Object(reply) => Ok(reply),
                _ => Err(Error::new(INVALID_REPLY, "reply is not an object").with_status(502)),
            }
        })
    }

    /// The state of remote control, or what `patch` made of it.
    pub fn remote(&self, patch: Option<Value>) -> BoxFuture<'_, Result<RemoteState>> {
        Box::pin(async move {
            let method = if patch.is_some() { "PATCH" } else { "GET" };
            Ok(RemoteState::parse(
                self.remote_json(method, REMOTE, patch).await?,
            )?)
        })
    }

    /// Makes a code that pairs a device.
    pub fn pair(&self) -> BoxFuture<'_, Result<RemotePairing>> {
        Box::pin(async move {
            let path = format!("{REMOTE}/pairings");
            Ok(RemotePairing::parse(
                self.remote_json("POST", &path, None).await?,
            )?)
        })
    }

    /// Forgets a paired device.
    pub fn revoke<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<RemoteState>> {
        Box::pin(async move {
            let id: String = url::form_urlencoded::byte_serialize(id.as_bytes()).collect();
            let path = format!("{REMOTE}/devices/{}", id.replace('+', "%20"));
            Ok(RemoteState::parse(
                self.remote_json("DELETE", &path, None).await?,
            )?)
        })
    }

    /// Lets another computer reach this one over a tunnel of its own: remote control goes on, but
    /// nothing is opened to the network.
    pub fn remote_computer(&self, no_code: bool) -> BoxFuture<'_, Result<RemoteComputer>> {
        let work = async move {
            let mut state = self.remote(None).await?;
            if !state.enabled {
                let private = json!({
                    "enabled": true, "lan": false, "tailscale": false, "cloudflare": { "mode": "off" },
                });
                state = self.remote(Some(private)).await?;
            }
            let code = if no_code {
                None
            } else {
                Some(self.pair().await?.code)
            };
            Ok(RemoteComputer {
                port: state.port,
                code,
            })
        };
        Box::pin(within(REMOTE_TIMEOUT, Box::pin(work)))
    }

    /// Any other request of the loopback API, for the paths `server` and `link`.
    pub fn call<'a>(
        &'a self,
        method: &'a str,
        path: &'a str,
        body: Option<Value>,
    ) -> BoxFuture<'a, Result<Value>> {
        Box::pin(self.json(method, path, body))
    }

    /// Asks the daemon to stop.
    pub fn shutdown(&self) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            self.json("POST", "/v1/shutdown", Some(json!({})))
                .await
                .map(drop)
        })
    }

    /// Asks the daemon to make place for a new one. That it agreed does not say that the new one is
    /// there: only its record and its answer do.
    pub fn restart(&self) -> BoxFuture<'_, Result<()>> {
        let asked = self.call("POST", "/v1/restart", Some(json!({})));
        Box::pin(async move { within(RESTART_TIMEOUT, asked).await.map(drop) })
    }

    /// The live events of a workspace, beginning with `stream.hello`. `after` continues an earlier
    /// stream from its last event id.
    pub fn events<'a>(
        &'a self,
        id: &'a str,
        after: Option<&'a str>,
    ) -> BoxFuture<'a, Result<EventReader>> {
        Box::pin(async move {
            let mut request = Request::builder()
                .method("GET")
                .uri(format!("/v1/workspaces/{id}/events"))
                .header("accept", "text/event-stream");
            if let Some(after) = after {
                request = request.header("last-event-id", after);
            }
            let (response, connection) = self.request(request, None).await?;
            if !response.status().is_success() {
                return Err(failure(response).await);
            }
            Ok(EventReader::new(
                Body::new(response.into_body()),
                connection,
            ))
        })
    }

    async fn remote_json(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value> {
        within(REMOTE_TIMEOUT, self.call(method, path, body)).await
    }

    async fn json(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value> {
        let mut request = Request::builder().method(method).uri(path);
        if body.is_some() {
            request = request.header("content-type", "application/json");
        }
        let (response, _connection) = self.request(request, body).await?;
        if !response.status().is_success() {
            return Err(failure(response).await);
        }
        json::parse(&text(response).await?)
    }

    /// One request on a connection of its own, which ends with the returned handle.
    async fn request(
        &self,
        request: axum::http::request::Builder,
        body: Option<Value>,
    ) -> Result<(hyper::Response<Incoming>, OnDrop)> {
        let body = body.map_or_else(Body::empty, |body| Body::from(json::stringify(&body)));
        let request = request
            .header("host", &self.host)
            .header("authorization", format!("Bearer {}", self.token))
            .body(body)
            .map_err(|error| Error::invalid(error.to_string()))?;
        let stream = TcpStream::connect(&self.host).await?;
        let (mut sender, connection) = http1::handshake(TokioIo::new(stream))
            .await
            .map_err(unreachable)?;
        let running = task::spawn(
            "daemon client",
            Box::pin(async move {
                let _ = connection.await;
            }),
        );
        let connection = OnDrop::new(Box::new(move || running.abort()));
        let response = sender.send_request(request).await.map_err(unreachable)?;
        Ok((response, connection))
    }
}

pub(crate) async fn within<T: Send>(limit: Duration, work: BoxFuture<'_, Result<T>>) -> Result<T> {
    timeout(limit, work)
        .await
        .unwrap_or_else(|_| Err(Error::timeout(limit)))
}

async fn text(response: hyper::Response<Incoming>) -> Result<String> {
    let bytes = axum::body::to_bytes(Body::new(response.into_body()), usize::MAX)
        .await
        .map_err(|error| Error::new(codes::IO, error.to_string()))?;
    Ok(lossy(bytes.to_vec()))
}

async fn failure(response: hyper::Response<Incoming>) -> Error {
    let status = response.status().as_u16();
    let details = match text(response).await {
        Ok(text) => json::parse(&text)
            .ok()
            .and_then(|body| Problem::parse(body).ok()),
        Err(_) => None,
    };
    match details {
        Some(problem) => refuse_because(status, problem.code, problem.detail, problem.reason),
        None => Error::new(HTTP_ERROR, format!("HTTP {status}")).with_status(status),
    }
}

fn unreachable(error: hyper::Error) -> Error {
    Error::new(codes::IO, format!("the daemon did not answer: {error}"))
}
