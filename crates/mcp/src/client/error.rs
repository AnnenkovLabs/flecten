//! Errors of the protocol library in the terms of this crate.

use fl_base::{Error, codes};
use rmcp::ServiceError;
use rmcp::model::ErrorData;
use rmcp::service::ClientInitializeError;
use rmcp::transport::DynamicTransportError;
use rmcp::transport::streamable_http_client::StreamableHttpError;

use crate::problem::{Failure, MCP_FAILED};

fn answered(error: ErrorData) -> Error {
    Error::new(MCP_FAILED, error.message.into_owned())
}

fn closed() -> Error {
    Failure::Closed.error("Connection closed")
}

fn transport(error: DynamicTransportError) -> Error {
    let error = error.error;
    let error = match error.downcast::<Error>() {
        Ok(error) => return *error,
        Err(error) => error,
    };
    match error.downcast::<StreamableHttpError<Error>>() {
        Ok(error) => match *error {
            StreamableHttpError::Client(error) => error,
            StreamableHttpError::Deserialize(error) => {
                Failure::NotMcp.error(format!("Invalid MCP message: {error}"))
            }
            StreamableHttpError::TransportChannelClosed => closed(),
            error => Failure::Closed.error(error.to_string()),
        },
        Err(error) => Failure::Closed.error(error.to_string()),
    }
}

/// The error of a request.
pub(super) fn request(error: ServiceError) -> Error {
    match error {
        ServiceError::McpError(error) => answered(error),
        ServiceError::TransportSend(error) => transport(error),
        ServiceError::TransportClosed => closed(),
        ServiceError::Cancelled { .. } => Error::cancelled(),
        ServiceError::Timeout { .. } => Error::new(codes::TIMEOUT, "Request timed out"),
        error @ (ServiceError::UnexpectedResponse | ServiceError::ResponseDecode { .. }) => {
            Failure::NotMcp.error(error.to_string())
        }
        error => Error::new(MCP_FAILED, error.to_string()),
    }
}

/// The answer to `server/discover` came, but it is none of a server that knows this request.
pub(super) fn is_older(error: &ClientInitializeError) -> bool {
    matches!(
        error,
        ClientInitializeError::JsonRpcError(_)
            | ClientInitializeError::ExpectedInitResult(_)
            | ClientInitializeError::ResponseDecode { .. }
            | ClientInitializeError::NoCompatibleProtocolVersion { .. }
    )
}

/// The error of a connection attempt.
pub(super) fn connect(error: ClientInitializeError) -> Error {
    match error {
        ClientInitializeError::TransportError { error, .. } => transport(error),
        ClientInitializeError::LegacyFallbackFailed { fallback, .. } => connect(*fallback),
        ClientInitializeError::JsonRpcError(error) => answered(error),
        ClientInitializeError::ConnectionClosed(_) => closed(),
        ClientInitializeError::Cancelled => Error::cancelled(),
        ClientInitializeError::NoCompatibleProtocolVersion {
            server_supported, ..
        } => {
            let versions: Vec<&str> = server_supported
                .iter()
                .map(|version| version.as_str())
                .collect();
            let text = format!(
                "The server speaks only protocol versions {}",
                versions.join(", ")
            );
            Error::new(MCP_FAILED, text)
        }
        error @ ClientInitializeError::ResponseTooLarge { .. } => {
            Error::new(codes::TOO_LARGE, error.to_string())
        }
        error => Failure::NotMcp.error(error.to_string()),
    }
}
