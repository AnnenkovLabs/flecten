use std::time::Duration;

use axum::body::Body;
use axum::extract::Request;
use futures_util::StreamExt;
use serde_json::Value;
use url::Url;

use fl_base::{Abort, BoxFuture, Error, Result, json, strings};
use fl_proto_services::remote::REMOTE_UPLOAD_MAX_BYTES;

use crate::command_check::MAX_COMMAND_BYTES;
use crate::problem::{ProblemCode, refuse};
use crate::server::ClientGone;

/// A sender that is silent for this long in the middle of a body is gone.
const BODY_IDLE: Duration = Duration::from_secs(30);

/// The refusal of a path that does not exist.
pub fn not_found() -> Error {
    refuse(404, ProblemCode::NotFound, "no such resource")
}

/// Refuses any other method than `methods`.
pub fn allow(request: &Request, methods: &[&str]) -> Result<()> {
    if methods.contains(&request.method().as_str()) {
        return Ok(());
    }
    let message = format!("use {}", methods.join(" or "));
    Err(refuse(405, ProblemCode::MethodNotAllowed, message))
}

/// The path without `.` and `..`: a route is chosen, and a request passed on to another computer, by
/// what the path means.
pub fn path(request: &Request) -> Result<String> {
    let url = Url::parse(&format!("http://localhost{}", request.uri().path()));
    Ok(url.map_err(|_| not_found())?.path().to_owned())
}

/// The value of a header. Repeated headers are joined as one that lists all values, with a comma or,
/// for cookies, a semicolon.
pub fn header(request: &Request, name: &str) -> Option<String> {
    let separator = if name == "cookie" { "; " } else { ", " };
    let mut values = request.headers().get_all(name).iter();
    let mut text = String::from_utf8_lossy(values.next()?.as_bytes()).into_owned();
    for value in values {
        text.push_str(separator);
        text.push_str(&String::from_utf8_lossy(value.as_bytes()));
    }
    Some(text)
}

/// The first query parameter with this name, decoded.
pub fn query(request: &Request, name: &str) -> Option<String> {
    let query = request.uri().query()?;
    url::form_urlencoded::parse(query.as_bytes())
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned())
}

/// Stops when the client goes away before its answer, for work that is worthless without it. All
/// other work of a handler goes on.
pub fn client_gone(request: &Request) -> Abort {
    let gone = request.extensions().get::<ClientGone>();
    gone.map_or_else(Abort::new, |gone| gone.0.clone())
}

/// Whether the request asks for a WebSocket.
pub(crate) fn is_web_socket(request: &Request) -> bool {
    header(request, "upgrade").is_some_and(|value| value.eq_ignore_ascii_case("websocket"))
}

/// A JSON body. The explicit content type keeps cross-site form posts out even without CORS.
pub fn body(request: Request) -> BoxFuture<'static, Result<Value>> {
    Box::pin(async move {
        let kind = header(&request, "content-type")
            .unwrap_or_default()
            .to_lowercase();
        if kind != "application/json" && !kind.starts_with("application/json;") {
            let message = "the body must be application/json";
            return Err(refuse(415, ProblemCode::UnsupportedMediaType, message));
        }
        let invalid = |_| refuse(400, ProblemCode::InvalidJson, "the body is not valid JSON");
        let bytes = read(request.into_body()).await?;
        let text = strings::lossy(bytes);
        json::parse(text.strip_prefix('\u{feff}').unwrap_or(&text)).map_err(invalid)
    })
}

async fn read(body: Body) -> Result<Vec<u8>> {
    let mut chunks = body.into_data_stream();
    let mut bytes = Vec::new();
    let mut size = 0;
    while let Some(chunk) = tokio::time::timeout(BODY_IDLE, chunks.next())
        .await
        .transpose()
    {
        let Ok(Ok(chunk)) = chunk else {
            return Err(refuse(
                400,
                ProblemCode::InvalidJson,
                "the body did not arrive",
            ));
        };
        size += chunk.len();
        if size <= MAX_COMMAND_BYTES {
            bytes.extend_from_slice(&chunk);
        } else if size as u64 > REMOTE_UPLOAD_MAX_BYTES {
            break;
        }
    }
    // A body that is only somewhat too long is read to its end, so its sender sees the answer.
    if size > MAX_COMMAND_BYTES {
        return Err(refuse(413, ProblemCode::TooLarge, "request exceeds 4 MiB"));
    }
    Ok(bytes)
}
