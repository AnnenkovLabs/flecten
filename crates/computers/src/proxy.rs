//! Opening a folder on another computer, and passing uploads and protocol requests on to it.

use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::Request;
use axum::http::{HeaderName, HeaderValue};
use axum::response::Response;
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_daemon_core::{
    Problem, ProblemCode, WorkspaceInfo, WorkspaceReply, allow, client_gone, header, refuse,
};
use fl_proto_services::remote::REMOTE_UPLOAD_MAX_BYTES;
use futures_util::StreamExt;
use serde_json::json;

use crate::connection::{Call, Connection};
use crate::pairing::PEER_TIMEOUT;

const PROXY: Duration = Duration::from_secs(10 * 60);
const SENT: [&str; 3] = ["content-type", "x-file-name", "range"];
const ANSWERED: [&str; 4] = [
    "content-type",
    "content-length",
    "content-range",
    "accept-ranges",
];

/// Opens the folder on the other computer, or returns the workspace that already serves it.
pub(crate) fn open_peer(
    connection: &Arc<Connection>,
    cwd: &str,
    projectless: bool,
    signal: &Abort,
) -> BoxFuture<'static, Result<WorkspaceInfo>> {
    let call = Call::new(reqwest::Method::POST, "/api/workspaces")
        .json(&json!({ "cwd": cwd, "projectless": projectless }))
        .until(signal.with_timeout(PEER_TIMEOUT));
    let reply = connection.call(call);
    Box::pin(async move {
        let reply = reply.await?;
        let status = reply.status();
        if [403, 404, 422].contains(&status) {
            let problem = reply
                .json()
                .await
                .ok()
                .and_then(|value| Problem::parse(value).ok());
            let detail = problem.map_or_else(
                || "The computer cannot open this folder.".to_owned(),
                |problem| problem.detail,
            );
            return Err(refuse(422, ProblemCode::InvalidWorkspace, detail));
        }
        if !reply.ok() {
            return Err(Error::internal(format!("The computer answered {status}.")));
        }
        Ok(WorkspaceReply::parse(reply.json().await?)?.workspace)
    })
}

pub(crate) struct ProxiedFolder {
    pub(crate) cwd: String,
    pub(crate) projectless: bool,
    /// Its workspace id there, once known.
    pub(crate) peer: Option<String>,
}

/// The upload as a body that another request can send.
fn pass_on(body: Body) -> reqwest::Body {
    let (send, mut receive) = tokio::sync::mpsc::channel(4);
    fl_base::task::spawn(
        "upload",
        Box::pin(async move {
            let mut body = body.into_data_stream();
            while let Some(chunk) = body.next().await {
                if send.send(chunk).await.is_err() {
                    break;
                }
            }
        }),
    );
    reqwest::Body::wrap_stream(futures_util::stream::poll_fn(move |context| {
        receive.poll_recv(context)
    }))
}

/// Forwards an upload or a protocol request of a folder to the computer it lives on.
pub(crate) fn proxy_peer(
    connection: Arc<Connection>,
    folder: ProxiedFolder,
    request: Request,
    rest: String,
    stop: Abort,
) -> BoxFuture<'static, Result<Response>> {
    let gone = client_gone(&request);
    Box::pin(async move {
        let upload = rest == "uploads";
        allow(&request, &[if upload { "POST" } else { "GET" }])?;
        let length = header(&request, "content-length").and_then(|value| value.parse::<u64>().ok());
        if length.is_some_and(|length| length > REMOTE_UPLOAD_MAX_BYTES) {
            return Err(refuse(413, ProblemCode::TooLarge, "upload exceeds 25 MiB"));
        }
        let signal = Abort::any(&[gone, stop]).with_timeout(PROXY);
        let id = match folder.peer {
            Some(id) => id,
            None => {
                open_peer(&connection, &folder.cwd, folder.projectless, &signal)
                    .await?
                    .id
            }
        };
        let query = request
            .uri()
            .query()
            .map_or_else(String::new, |query| format!("?{query}"));
        let method = reqwest::Method::from_bytes(request.method().as_str().as_bytes())
            .map_err(|_| Error::invalid("unknown method"))?;
        let mut call =
            Call::new(method, format!("/api/workspaces/{id}/{rest}{query}")).until(signal.clone());
        for name in SENT {
            if let Some(value) = header(&request, name) {
                call.headers.push((name, value));
            }
        }
        if upload {
            call.body = Some(pass_on(request.into_body()));
        }
        let reply = connection.call(call).await?;
        let answer = reply.response;
        let status = answer.status().as_u16();
        let headers: Vec<(&str, HeaderValue)> = ANSWERED
            .iter()
            .filter_map(|name| {
                let value = answer.headers().get(*name)?.as_bytes();
                Some((*name, HeaderValue::from_bytes(value).ok()?))
            })
            .collect();
        let body = answer.bytes_stream().take_until(signal.cancelled());
        let mut response = Response::new(Body::from_stream(body));
        *response.status_mut() = axum::http::StatusCode::from_u16(status)
            .map_err(|_| Error::internal("The computer answered no status."))?;
        for (name, value) in headers {
            response
                .headers_mut()
                .insert(HeaderName::from_static(name), value);
        }
        Ok(response)
    })
}
