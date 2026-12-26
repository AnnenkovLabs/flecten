//! Streamable HTTP over the address of a server.

use std::collections::HashMap;
use std::sync::Arc;

use fl_base::Error;
use futures_util::StreamExt;
use futures_util::stream::BoxStream;
use reqwest::header::{ACCEPT, CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue};
use reqwest::{Method, Response, StatusCode};
use rmcp::model::{
    ClientJsonRpcMessage, ClientRequest, ErrorData, JsonRpcMessage, RequestId, ServerJsonRpcMessage,
};
use rmcp::transport::streamable_http_client::{
    StreamableHttpClient, StreamableHttpError, StreamableHttpPostResponse,
    StreamableHttpResponseLimits,
};
use sse_stream::{Error as SseError, Sse, SseStream};

use super::http::HttpServer;
use crate::problem::{Failure, MCP_FAILED};
use crate::web;

const SESSION_ID: HeaderName = HeaderName::from_static("mcp-session-id");
const LAST_EVENT_ID: HeaderName = HeaderName::from_static("last-event-id");
const PROTOCOL_VERSION: &str = "mcp-protocol-version";
const EVENT_STREAM: &str = "text/event-stream";
const JSON: &str = "application/json";
/// Stands for the session of a server that keeps none. The transport opens the stream of server
/// messages only for a session, and such a server may offer it too.
const NO_SESSION: &str = "none";
/// Five attachments of 10 MiB in Base64 fit.
const MAX_JSON: usize = 80 * 1024 * 1024;
const MAX_ERROR: usize = 64 * 1024;

type Failed = StreamableHttpError<Error>;
type Headers = HashMap<HeaderName, HeaderValue>;

fn failed(error: Error) -> Failed {
    StreamableHttpError::Client(error)
}

fn header(value: &str) -> Result<HeaderValue, Failed> {
    HeaderValue::from_str(value).map_err(|error| failed(Error::invalid(error.to_string())))
}

fn request_headers(session: Option<&str>, custom: Headers) -> Result<HeaderMap, Failed> {
    let mut headers: HeaderMap = custom.into_iter().collect();
    if let Some(session) = session.filter(|session| *session != NO_SESSION) {
        headers.insert(SESSION_ID, header(session)?);
    }
    Ok(headers)
}

/// What a refused request means. The first request asks an unknown server for its version, so its
/// refusals say that in place of quoting the page.
fn refusal(status: StatusCode, text: &str, probe: bool) -> Error {
    let code = status.as_u16();
    let message = match code {
        401 if probe => {
            "Version negotiation failed: the server requires authorization (HTTP 401)".into()
        }
        403 if probe => "Version negotiation failed: the server denied access (HTTP 403)".into(),
        500.. if probe => {
            format!("Version negotiation failed: the server answered the probe with HTTP {code}")
        }
        _ => format!("Error POSTing to endpoint: {text}"),
    };
    Error::new(MCP_FAILED, message).with_status(code)
}

/// The JSON-RPC error in the body of a refused request.
fn rpc_error(text: &str) -> Option<ErrorData> {
    match fl_base::json::from_str::<ServerJsonRpcMessage>(text) {
        Ok(JsonRpcMessage::Error(error)) => Some(error.error),
        _ => None,
    }
}

fn is_modern(headers: &Headers) -> bool {
    headers.iter().any(|(name, value)| {
        name.as_str() == PROTOCOL_VERSION && value.as_bytes() >= b"2026-07-28".as_slice()
    })
}

struct Sent {
    /// Set for a request, which waits for an answer.
    id: Option<RequestId>,
    probe: bool,
    initialize: bool,
    modern: bool,
}

impl Sent {
    fn new(message: &ClientJsonRpcMessage, headers: &Headers) -> Self {
        let request = match message {
            JsonRpcMessage::Request(request) => Some(request),
            _ => None,
        };
        let is =
            |check: fn(&ClientRequest) -> bool| request.is_some_and(|sent| check(&sent.request));
        Self {
            id: request.map(|request| request.id.clone()),
            probe: is(|request| matches!(request, ClientRequest::DiscoverRequest(_))),
            initialize: is(|request| matches!(request, ClientRequest::InitializeRequest(_))),
            modern: is_modern(headers),
        }
    }

    /// A refusal that is an answer: a modern server reports errors with 400, and a server from
    /// before `server/discover` refuses the probe in its own way.
    fn answered(&self, status: StatusCode, text: &str) -> Option<StreamableHttpPostResponse> {
        let id = self.id.clone()?;
        let error = rpc_error(text);
        let legacy = self.probe && status.is_client_error();
        let error = match error {
            Some(error) if legacy || (status == StatusCode::BAD_REQUEST && self.modern) => error,
            None if legacy => {
                ErrorData::invalid_request(refusal(status, text, false).message, None)
            }
            _ => return None,
        };
        let message = ServerJsonRpcMessage::error(error, Some(id));
        Some(StreamableHttpPostResponse::Json(message, None))
    }
}

fn events(server: HttpServer, response: Response) -> BoxStream<'static, Result<Sse, SseError>> {
    SseStream::from_bytes_stream(response.bytes_stream())
        .inspect(move |event| {
            if let Err(error) = event {
                server.report(&format!("SSE stream disconnected: {error}"));
            }
        })
        .boxed()
}

async fn post(
    server: HttpServer,
    message: ClientJsonRpcMessage,
    session: Option<Arc<str>>,
    custom: Headers,
) -> Result<StreamableHttpPostResponse, Failed> {
    let sent = Sent::new(&message, &custom);
    let mut headers = request_headers(session.as_deref(), custom)?;
    headers.insert(CONTENT_TYPE, HeaderValue::from_static(JSON));
    headers.insert(
        ACCEPT,
        HeaderValue::from_static("application/json, text/event-stream"),
    );
    let body = serde_json::to_vec(&message)?.into();
    let url = server.url().clone();
    let response = server
        .send(Method::POST, &url, &headers, Some(body))
        .await
        .map_err(failed)?;
    let status = response.status();
    if !status.is_success() {
        if let Some(error) = server.insufficient_scope(&response) {
            return Err(failed(error));
        }
        let text = web::read_start(response, MAX_ERROR).await;
        if !matches!(status.as_u16(), 401 | 403)
            && let Some(answer) = sent.answered(status, &text)
        {
            return Ok(answer);
        }
        return Err(failed(refusal(status, &text, sent.probe)));
    }
    if sent.id.is_none() || matches!(status, StatusCode::ACCEPTED | StatusCode::NO_CONTENT) {
        return Ok(StreamableHttpPostResponse::Accepted);
    }
    let session = response
        .headers()
        .get(SESSION_ID)
        .and_then(|value| value.to_str().ok());
    let session = session
        .or(sent.initialize.then_some(NO_SESSION))
        .map(str::to_owned);
    match web::media_type(response.headers()).as_deref() {
        Some(EVENT_STREAM) => Ok(StreamableHttpPostResponse::Sse(
            events(server, response),
            session,
        )),
        Some(JSON) => {
            let bytes = web::read_all(response, MAX_JSON).await.map_err(failed)?;
            let message = fl_base::json::from_slice(&bytes).map_err(|error| {
                failed(Failure::NotMcp.error(format!("Invalid MCP message: {error}")))
            })?;
            Ok(StreamableHttpPostResponse::Json(message, session))
        }
        other => {
            let text = format!("Unexpected content type: {}", other.unwrap_or("none"));
            Err(failed(Failure::NotMcp.error(text)))
        }
    }
}

impl StreamableHttpClient for HttpServer {
    type Error = Error;

    async fn post_message(
        &self,
        _uri: Arc<str>,
        message: ClientJsonRpcMessage,
        session_id: Option<Arc<str>>,
        _auth_header: Option<String>,
        custom_headers: Headers,
    ) -> Result<StreamableHttpPostResponse, Failed> {
        post(self.clone(), message, session_id, custom_headers).await
    }

    async fn post_message_with_response_limits(
        &self,
        _uri: Arc<str>,
        message: ClientJsonRpcMessage,
        session_id: Option<Arc<str>>,
        _auth_header: Option<String>,
        custom_headers: Headers,
        _limits: StreamableHttpResponseLimits,
    ) -> Result<StreamableHttpPostResponse, Failed> {
        post(self.clone(), message, session_id, custom_headers).await
    }

    async fn delete_session(
        &self,
        _uri: Arc<str>,
        session_id: Arc<str>,
        _auth_header: Option<String>,
        custom_headers: Headers,
    ) -> Result<(), Failed> {
        if &*session_id == NO_SESSION {
            return Ok(());
        }
        let headers = request_headers(Some(&session_id), custom_headers)?;
        // A server may not support this; the session then ends by itself. A goodbye is not worth
        // a new token either.
        self.attempt(&Method::DELETE, self.url(), &headers, None)
            .await
            .map_err(failed)?;
        Ok(())
    }

    async fn get_stream(
        &self,
        _uri: Arc<str>,
        session_id: Option<Arc<str>>,
        last_event_id: Option<String>,
        _auth_header: Option<String>,
        custom_headers: Headers,
    ) -> Result<BoxStream<'static, Result<Sse, SseError>>, Failed> {
        let mut headers = request_headers(session_id.as_deref(), custom_headers)?;
        headers.insert(ACCEPT, HeaderValue::from_static(EVENT_STREAM));
        if let Some(id) = last_event_id {
            headers.insert(LAST_EVENT_ID, header(&id)?);
        }
        let response = self
            .send(Method::GET, self.url(), &headers, None)
            .await
            .map_err(failed)?;
        let status = response.status();
        let sessionless = session_id.as_deref() == Some(NO_SESSION);
        if status == StatusCode::METHOD_NOT_ALLOWED || (sessionless && status.is_client_error()) {
            return Err(StreamableHttpError::ServerDoesNotSupportSse);
        }
        if !status.is_success() {
            let text = format!("Failed to open SSE stream: HTTP {}", status.as_u16());
            self.report(&text);
            return Err(failed(
                Error::new(MCP_FAILED, text).with_status(status.as_u16()),
            ));
        }
        if web::media_type(response.headers()).as_deref() != Some(EVENT_STREAM) {
            return Err(StreamableHttpError::ServerDoesNotSupportSse);
        }
        Ok(events(self.clone(), response))
    }
}
