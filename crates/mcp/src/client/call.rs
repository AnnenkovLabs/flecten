//! One request with everything a server may do before it answers: report progress and ask the
//! person, on newer protocols by an answer that wants more input.

use std::time::Duration;

use fl_base::{Error, Result};
use rmcp::RoleClient;
use rmcp::model::{
    CancelledNotificationParam, ClientRequest, DEFAULT_MRTR_MAX_ROUNDS, InputRequest,
    InputRequiredResult, InputResponses, ProgressToken, RequestId, ServerResult,
};
use rmcp::service::{Peer, PeerRequestOptions};

use super::error;
use super::handler::{OnProgress, Shared};
use crate::problem::{Failure, MCP_FAILED};

/// What the server gets when it is asked again.
#[derive(Default)]
pub(super) struct Round {
    pub responses: Option<InputResponses>,
    pub state: Option<String>,
}

/// Takes back a request that nobody waits for any more.
struct Pending<'a> {
    peer: &'a Peer<RoleClient>,
    shared: &'a Shared,
    token: ProgressToken,
    id: Option<RequestId>,
}

impl Drop for Pending<'_> {
    fn drop(&mut self) {
        self.shared.progress().remove(&self.token);
        let Some(id) = self.id.take() else { return };
        let reason = Some("request abandoned by the caller".to_owned());
        let (peer, params) = (
            self.peer.clone(),
            CancelledNotificationParam::new(Some(id), reason),
        );
        // The caller is gone, so the notice goes out on its own.
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move { peer.notify_cancelled(params).await });
        }
    }
}

async fn once(
    peer: &Peer<RoleClient>,
    shared: &Shared,
    request: ClientRequest,
    on_progress: Option<&OnProgress>,
) -> Result<ServerResult> {
    let options = PeerRequestOptions::no_options();
    let handle = Box::pin(peer.send_cancellable_request(request, options))
        .await
        .map_err(error::request)?;
    let token = handle.progress_token.clone();
    if let Some(on_progress) = on_progress {
        shared.progress().insert(token.clone(), on_progress.clone());
    }
    let mut pending = Pending {
        peer,
        shared,
        token,
        id: Some(handle.id.clone()),
    };
    let result = Box::pin(handle.await_response()).await;
    pending.id = None;
    result.map_err(error::request)
}

/// Sends the request that `make` builds until the server answers it for good.
pub(super) async fn drive(
    peer: &Peer<RoleClient>,
    shared: &Shared,
    make: impl Fn(Round) -> ClientRequest,
    on_progress: Option<OnProgress>,
) -> Result<ServerResult> {
    let mut round = Round::default();
    let mut waits = 0;
    for _ in 0..DEFAULT_MRTR_MAX_ROUNDS {
        match once(peer, shared, make(round), on_progress.as_ref()).await? {
            ServerResult::InputRequiredResult(asked) => {
                round = answer(shared, asked, &mut waits).await?;
            }
            ServerResult::CreateTaskResult(_) => {
                return Err(Failure::NotMcp
                    .error("The server answered with a task, which was not asked for"));
            }
            result => return Ok(result),
        }
    }
    let text = format!("The server asked for more input {DEFAULT_MRTR_MAX_ROUNDS} times");
    Err(Error::new(MCP_FAILED, text))
}

async fn answer(shared: &Shared, asked: InputRequiredResult, waits: &mut u32) -> Result<Round> {
    let requests = asked.input_requests.unwrap_or_default();
    if requests.is_empty() {
        if asked.request_state.is_none() {
            return Err(Failure::NotMcp.error("The server asked for input without a question"));
        }
        // The server only wants time.
        tokio::time::sleep(Duration::from_millis(250.min(50 << (*waits).min(3)))).await;
        *waits += 1;
        return Ok(Round {
            responses: None,
            state: asked.request_state,
        });
    }
    *waits = 0;
    let mut responses = InputResponses::new();
    for (key, request) in requests {
        let InputRequest::Elicitation(request) = request else {
            let text = "The server asked for input that Flecten does not offer";
            return Err(Error::new(MCP_FAILED, text));
        };
        let result = shared.elicit(serde_json::to_value(request.params)?).await;
        responses.insert(key, serde_json::to_value(result)?);
    }
    Ok(Round {
        responses: Some(responses),
        state: asked.request_state,
    })
}
