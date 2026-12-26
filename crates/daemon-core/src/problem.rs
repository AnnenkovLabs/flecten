use axum::body::Body;
use axum::http::{HeaderName, HeaderValue, StatusCode, header};
use axum::response::Response;
use fl_base::redact::redact;
use fl_base::{Code, Error};
use fl_proto::str_enum;
use fl_proto_services::computers::ComputerErrorCode;
use serde_json::{Value, json};

str_enum!(
    /// Every `code` a problem response can carry.
    ProblemCode {
        CommandRefused = "command_refused",
        CommandTimeout = "command_timeout",
        Internal = "internal",
        ProjectForbidden = "project_forbidden",
        InvalidPairing = "invalid_pairing",
        InvalidRemote = "invalid_remote",
        InvalidUpload = "invalid_upload",
        PairRateLimited = "pair_rate_limited",
        RemoteDisabled = "remote_disabled",
        TooLarge = "too_large",
        InvalidClient = "invalid_client",
        InvalidCommand = "invalid_command",
        InvalidJson = "invalid_json",
        InvalidWorkspace = "invalid_workspace",
        MethodNotAllowed = "method_not_allowed",
        MisdirectedRequest = "misdirected_request",
        NotFound = "not_found",
        OriginForbidden = "origin_forbidden",
        RuntimeExited = "runtime_exited",
        ShuttingDown = "shutting_down",
        Unauthenticated = "unauthenticated",
        UnsupportedMediaType = "unsupported_media_type",
        UpgradeFailed = "upgrade_failed",
        UpgradeRequired = "upgrade_required",
        WorkspaceConflict = "workspace_conflict",
        WorkspaceNotFound = "workspace_not_found",
    }
);

/// A daemon answered with a status but without problem details.
pub const HTTP_ERROR: Code = Code::new("http_error");
/// A daemon answered with a document of another shape.
pub const INVALID_REPLY: Code = Code::new("invalid_reply");
/// The running daemon speaks another version of the protocol.
pub const PROTOCOL_MISMATCH: Code = Code::new("protocol_mismatch");

/// What an error says when the daemon itself refused: an HTTP status and a stable code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    pub status: u16,
    pub code: ProblemCode,
    /// Why a connection to another computer failed, when that is what was refused.
    pub reason: Option<ComputerErrorCode>,
}

/// An error that a client gets as problem details.
pub fn refuse(status: u16, code: ProblemCode, message: impl Into<String>) -> Error {
    refuse_because(status, code, message, None)
}

/// `refuse` with the reason why another computer was not reached.
pub fn refuse_because(
    status: u16,
    code: ProblemCode,
    message: impl Into<String>,
    reason: Option<ComputerErrorCode>,
) -> Error {
    let refused = Refused {
        status,
        code,
        reason,
    };
    Error::new(Code::new(code.as_str()), message)
        .with_status(status)
        .with_detail(refused)
}

/// The refusal in an error; `None` for any other failure.
pub fn refused(error: &Error) -> Option<&Refused> {
    error.detail::<Refused>()
}

/// An answer with a JSON document.
pub fn json(status: u16, body: &Value) -> Response {
    raw_json(status, fl_base::json::stringify(body))
}

/// An answer whose body already is one JSON document, such as a response line of a runtime.
pub fn raw_json(status: u16, body: String) -> Response {
    respond(status, "application/json; charset=utf-8", body)
}

/// RFC 9457 problem details. Clients branch on `code`, never on the text.
pub fn problem(
    status: u16,
    code: ProblemCode,
    detail: &str,
    headers: &[(&'static str, &'static str)],
    reason: Option<ComputerErrorCode>,
) -> Response {
    let mut body = json!({
        "type": "about:blank",
        "title": title(status),
        "status": status,
        "code": code.as_str(),
        "detail": redact(detail),
    });
    if let Some(reason) = reason {
        body["reason"] = reason.as_str().into();
    }
    let text = fl_base::json::stringify(&body);
    let mut response = respond(status, "application/problem+json; charset=utf-8", text);
    for (name, value) in headers {
        let name = HeaderName::from_static(name);
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

/// The answer to a request that failed. Anything but a refusal of the daemon is internal.
pub fn problem_of(error: &Error) -> Response {
    match refused(error) {
        Some(Refused {
            status,
            code,
            reason,
        }) => problem(*status, *code, &error.message, &[], *reason),
        None => problem(500, ProblemCode::Internal, &error.message, &[], None),
    }
}

fn title(status: u16) -> &'static str {
    match status {
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        413 => "Content Too Large",
        415 => "Unsupported Media Type",
        421 => "Misdirected Request",
        422 => "Unprocessable Content",
        426 => "Upgrade Required",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "Error",
    }
}

fn respond(status: u16, content_type: &'static str, body: String) -> Response {
    let mut response = Response::new(Body::from(body));
    *response.status_mut() =
        StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    response
}
