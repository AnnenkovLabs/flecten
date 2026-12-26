//! `GET /api/computer/ports` and `/api/computer/ports/<port>` for a computer that added this one.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use axum::extract::Request;
use axum::response::Response;
use fl_base::paths::read_daemon_record;
use fl_base::{BoxFuture, Result};
use fl_daemon_core::{
    Connect, DeviceConnection, ProblemCode, Socket, SocketHandler, allow, json, not_found, refuse,
    upgrade, upgrade_required,
};
use tokio::net::TcpStream;
use tokio::time::timeout;

use crate::port_list::listening;
use crate::port_pipe::{Pipe, PipeLink, pipe};

/// Forwarded connections open at once on this computer.
const MAX_CONNECTIONS: usize = 256;
const DIAL: Duration = Duration::from_secs(10);

static OPEN: AtomicUsize = AtomicUsize::new(0);

/// One place among the forwarded connections.
struct Place;

impl Place {
    fn take() -> Option<Self> {
        if OPEN.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
            OPEN.fetch_sub(1, Ordering::SeqCst);
            return None;
        }
        Some(Self)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        OPEN.fetch_sub(1, Ordering::SeqCst);
    }
}

/// What the route needs from the listener.
pub struct PortsContext {
    pub profile: PathBuf,
    /// The port of the listener itself.
    pub own: u16,
    /// Renews the session of the device.
    pub cookie: Option<String>,
    /// Registers the socket with the device, so revoking the device closes it.
    pub connect: Connect,
}

/// The loopback port of this daemon itself: its token gives everything, so it is never forwarded.
fn management_port(profile: &std::path::Path) -> Option<u16> {
    let record = read_daemon_record(profile)?;
    url::Url::parse(&record.url).ok()?.port_or_known_default()
}

impl PipeLink for Socket {
    fn text(&self, text: String) {
        Socket::text(self, text);
    }

    fn binary(&self, data: Vec<u8>) {
        Socket::binary(self, data);
    }

    fn close(&self) {
        Socket::close(self, 1000, "");
    }
}

struct PortSocket {
    pipe: Pipe,
    _device: Box<dyn DeviceConnection>,
    _place: Place,
}

impl SocketHandler for PortSocket {
    fn text(&mut self, text: &str) {
        self.pipe.message_text(text);
    }

    fn binary(&mut self, data: &[u8]) {
        self.pipe.message_binary(data);
    }

    fn closed(&mut self, _: u16) {
        self.pipe.closed();
    }
}

async fn dial(port: u16, host: &str) -> Option<TcpStream> {
    timeout(DIAL, TcpStream::connect((host, port)))
        .await
        .ok()?
        .ok()
}

/// The list of ports without `target`, a socket to that port with it.
pub fn ports_route(
    request: Request,
    target: Option<String>,
    context: PortsContext,
) -> BoxFuture<'static, Result<Response>> {
    Box::pin(async move {
        allow(&request, &["GET"])?;
        let management = management_port(&context.profile);
        let Some(target) = target else {
            let mut ports = listening().await;
            ports.retain(|entry| Some(entry.port) != management && entry.port != context.own);
            return Ok(json(200, &serde_json::json!({ "ports": ports })));
        };
        let port = target
            .parse::<u16>()
            .ok()
            .filter(|port| *port > 0 && Some(*port) != management)
            .ok_or_else(not_found)?;
        let place = Place::take().ok_or_else(|| {
            refuse(
                429,
                ProblemCode::CommandRefused,
                "Too many forwarded connections.",
            )
        })?;
        let tcp = match dial(port, "127.0.0.1").await {
            Some(tcp) => Some(tcp),
            None => dial(port, "::1").await,
        };
        let tcp = tcp.ok_or_else(|| {
            refuse(
                502,
                ProblemCode::CommandRefused,
                "Nothing answers on this port.",
            )
        })?;
        if let Some(refusal) = upgrade_required(&request) {
            return Ok(refusal);
        }
        let connect = context.connect;
        let open = Box::new(move |socket: Socket| -> Box<dyn SocketHandler> {
            let closing = socket.clone();
            let device = connect(Box::new(move || {
                Socket::close(&closing, 1008, "device disconnected");
            }));
            Box::new(PortSocket {
                pipe: pipe(tcp, Arc::new(socket)),
                _device: device,
                _place: place,
            })
        });
        Ok(upgrade(request, context.cookie, open).await)
    })
}
