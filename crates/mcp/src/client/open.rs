//! Connecting: which transport and which version of the protocol a server speaks.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use fl_base::{Error, Result, codes};
use fl_config::{McpHttpServerConfig, McpProtocol, McpServerConfig, McpStdioServerConfig};
use rmcp::RoleClient;
use rmcp::model::ProtocolVersion;
use rmcp::service::{
    ClientInitializeError, ClientLifecycleMode, serve_client_with_lifecycle_and_ct,
};
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use rmcp::transport::{IntoTransport, StreamableHttpClientTransport};
use tokio_util::sync::CancellationToken;

use super::Client;
use super::error;
use super::handler::{ClientEvents, Handler, Shared};
use crate::oauth::TokenProvider;
use crate::problem::{Failure, MCP_FAILED};
use crate::transport::http::{HttpServer, Report};
use crate::transport::login_path::login_path;
use crate::transport::sse::SseTransport;
use crate::transport::stdio;

/// First version that has no `initialize`; older ones are asked for in it.
const FIRST_MODERN: &str = "2026-07-28";
/// How long the library waits for an answer to `server/discover`.
const PROBE: Duration = Duration::from_secs(10);

/// Everything a connection attempt needs.
pub(crate) struct Opening<'a> {
    pub config: &'a McpServerConfig,
    pub cwd: &'a Path,
    pub provider: Option<Arc<dyn TokenProvider>>,
    /// The server may ask the person.
    pub interactive: bool,
    pub events: Arc<dyn ClientEvents>,
    pub report: Report,
    pub on_stderr: Arc<dyn Fn(String) + Send + Sync>,
}

/// How to agree on a version.
#[derive(Clone)]
enum Wanted {
    /// The newest that both know.
    Auto,
    /// Only `initialize`.
    Legacy,
    /// Only this one.
    Exactly(ProtocolVersion),
}

impl Wanted {
    fn http(config: &McpHttpServerConfig) -> Result<Self> {
        match config.protocol_version.as_deref() {
            None | Some("auto") => Ok(Self::Auto),
            Some("legacy") => Ok(Self::Legacy),
            Some(version) => Ok(Self::Exactly(fl_base::json::from_value(version.into())?)),
        }
    }

    fn stdio(config: &McpStdioServerConfig) -> Self {
        match config.protocol {
            McpProtocol::Auto => Self::Auto,
            McpProtocol::Legacy => Self::Legacy,
            McpProtocol::V20260728 => Self::Exactly(ProtocolVersion::V_2026_07_28),
        }
    }

    fn mode(&self) -> ClientLifecycleMode {
        match self {
            Self::Auto => ClientLifecycleMode::Auto {
                preferred_versions: vec![ProtocolVersion::V_2026_07_28],
                legacy_version: None,
            },
            Self::Exactly(version) if self.probes() => ClientLifecycleMode::Discover {
                preferred_versions: vec![version.clone()],
            },
            Self::Legacy | Self::Exactly(_) => ClientLifecycleMode::Initialize,
        }
    }

    /// The version to ask for in `initialize`.
    fn version(&self) -> ProtocolVersion {
        match self {
            Self::Exactly(version) => version.clone(),
            Self::Auto | Self::Legacy => ProtocolVersion::V_2025_11_25,
        }
    }

    /// The first message is not `initialize`.
    fn probes(&self) -> bool {
        match self {
            Self::Auto => true,
            Self::Exactly(version) => version.as_str() >= FIRST_MODERN,
            Self::Legacy => false,
        }
    }

    fn refused(&self, error: ClientInitializeError) -> Refused {
        let older = matches!(self, Self::Auto) && error::is_older(&error);
        Refused {
            error: self.error(error),
            older,
        }
    }

    fn error(&self, error: ClientInitializeError) -> Error {
        match (self, &error) {
            (
                Self::Exactly(version),
                ClientInitializeError::JsonRpcError(_)
                | ClientInitializeError::NoCompatibleProtocolVersion { .. },
            ) if self.probes() => Error::new(
                MCP_FAILED,
                format!(
                    "Version negotiation failed: the server did not offer pinned protocol version {} via server/discover (no fallback in pin mode)",
                    version.as_str()
                ),
            ),
            _ => error::connect(error),
        }
    }
}

/// Why a server could not be connected.
struct Refused {
    error: Error,
    /// The server may still know `initialize`, but only on a new connection.
    older: bool,
}

impl From<Error> for Refused {
    fn from(error: Error) -> Self {
        Self {
            error,
            older: false,
        }
    }
}

fn millis(config: &McpServerConfig) -> Duration {
    Duration::from_millis(match config {
        McpServerConfig::Http(http) => http.timeout_ms,
        McpServerConfig::Stdio(stdio) => stdio.timeout_ms,
    })
}

impl Opening<'_> {
    async fn serve<T, E, A>(
        &self,
        transport: T,
        wanted: &Wanted,
        limit: Duration,
    ) -> Result<Client, Refused>
    where
        T: IntoTransport<RoleClient, E, A>,
        E: std::error::Error + Send + Sync + 'static,
    {
        let shared = Shared::new(self.events.clone(), self.interactive, wanted.version());
        let stop = CancellationToken::new();
        // Closes the transport when this future is dropped half way.
        let guard = stop.clone().drop_guard();
        let serving = serve_client_with_lifecycle_and_ct(
            Handler(shared.clone()),
            transport,
            wanted.mode(),
            stop.clone(),
        );
        let probe = if matches!(wanted, Wanted::Auto) {
            PROBE
        } else {
            Duration::ZERO
        };
        let service = tokio::time::timeout(limit + probe, Box::pin(serving))
            .await
            .map_err(|_| Error::new(codes::TIMEOUT, "Request timed out"))?
            .map_err(|error| wanted.refused(error))?;
        let client = Client::new(service, shared, millis(self.config), stop).await;
        let _ = guard.disarm();
        let agreed = client.protocol().unwrap_or_default();
        if matches!(wanted, Wanted::Exactly(version) if version.as_str() != agreed) {
            client.close().await;
            let text = format!("Server's protocol version is not supported: {agreed}");
            return Err(Error::new(MCP_FAILED, text).into());
        }
        Ok(client)
    }

    async fn http(&self, config: &McpHttpServerConfig) -> Result<Client> {
        let limit = Duration::from_millis(config.timeout_ms);
        let server = HttpServer::new(config, self.provider.clone(), self.report.clone())?;
        // A forgotten session is reported, and the connection is opened anew with fresh lists.
        let transport = || {
            let settings = StreamableHttpClientTransportConfig::with_uri(config.url.as_str())
                .reinit_on_expired_session(false);
            StreamableHttpClientTransport::with_client(server.clone(), settings)
        };
        let wanted = Wanted::http(config)?;
        let started = Instant::now();
        let mut result = self.serve(transport(), &wanted, limit).await;
        if matches!(&result, Err(refused) if refused.older) {
            result = self.serve(transport(), &Wanted::Legacy, limit).await;
        }
        // The library gave up on a slow answer to `server/discover`, but `initialize` is not known.
        if matches!(wanted, Wanted::Auto)
            && started.elapsed() >= PROBE
            && matches!(&result, Err(refused) if refused.error.code != codes::TIMEOUT)
        {
            let modern = Wanted::Exactly(ProtocolVersion::V_2026_07_28);
            result = self.serve(transport(), &modern, limit).await.or(result);
        }
        let mut error = match result {
            Ok(client) => return Ok(client),
            Err(refused) => refused.error,
        };
        if Failure::of(&error) == Some(&Failure::Unreachable) && wanted.probes() {
            error.message = format!("Version negotiation probe failed: {}", error.message);
        }
        if !matches!(error.status(), Some(400 | 404 | 405)) {
            return Err(error);
        }
        // Servers from before Streamable HTTP speak only SSE.
        let fallback = async {
            let transport = tokio::time::timeout(limit, SseTransport::open(server))
                .await
                .ok()?
                .ok()?;
            self.serve(transport, &Wanted::Legacy, limit).await.ok()
        };
        fallback.await.ok_or(error)
    }

    async fn stdio(&self, config: &McpStdioServerConfig) -> Result<Client> {
        let limit = Duration::from_millis(config.timeout_ms);
        let login = login_path().await;
        let start = || {
            let on_stderr = self.on_stderr.clone();
            let on_stderr = Box::new(move |text| on_stderr(text));
            stdio::start(config, self.cwd, login, on_stderr)
        };
        let wanted = Wanted::stdio(config);
        let mut result = self.serve(start()?, &wanted, limit).await;
        // Some servers end at a first message that is not `initialize`.
        let ended = |error| Failure::of(error) == Some(&Failure::Closed);
        if matches!(wanted, Wanted::Auto)
            && matches!(&result, Err(refused) if refused.older || ended(&refused.error))
        {
            result = self.serve(start()?, &Wanted::Legacy, limit).await;
        }
        result.map_err(|refused| refused.error)
    }
}

/// Connects to a local process or a remote address.
pub(crate) async fn open(opening: Opening<'_>) -> Result<Client> {
    match opening.config {
        McpServerConfig::Http(config) => opening.http(config).await,
        McpServerConfig::Stdio(config) => opening.stdio(config).await,
    }
}
