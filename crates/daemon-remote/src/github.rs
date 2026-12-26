//! `POST /api/github/webhook`: no device cookie. The signature of the raw body is checked before
//! anything is parsed; the answer is 202 at once and the Lines runtime handles the delivery.

use axum::extract::Request;
use axum::response::Response;
use fl_base::{BoxFuture, Result, strings};
use fl_daemon_core::{MAX_COMMAND_BYTES, ProblemCode, allow, header, json, refuse};

use crate::files::read_body;

/// Where a verified GitHub delivery goes.
pub trait GitHubHook: Send + Sync {
    /// Whether `signature`, the value of `x-hub-signature-256`, matches the raw body.
    fn verify(&self, raw: Vec<u8>, signature: Option<String>) -> BoxFuture<'static, bool>;
    /// Takes a verified delivery; returns at once.
    fn deliver(&self, id: String, event: String, body: String);
}

pub(crate) async fn receive_webhook(request: Request, hook: &dyn GitHubHook) -> Result<Response> {
    allow(&request, &["POST"])?;
    let signature = header(&request, "x-hub-signature-256");
    let id = header(&request, "x-github-delivery").filter(|id| !id.is_empty());
    let event = header(&request, "x-github-event").filter(|event| !event.is_empty());
    let raw = read_body(
        request,
        MAX_COMMAND_BYTES as u64,
        "request exceeds size limit",
    )
    .await?;
    if !hook.verify(raw.clone(), signature).await {
        return Err(refuse(
            401,
            ProblemCode::Unauthenticated,
            "invalid signature",
        ));
    }
    let (Some(id), Some(event)) = (id, event) else {
        return Err(refuse(
            400,
            ProblemCode::InvalidRemote,
            "missing delivery headers",
        ));
    };
    hook.deliver(id, event, strings::lossy(raw));
    Ok(json(202, &serde_json::json!({ "accepted": true })))
}
