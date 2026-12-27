use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{FromRequestParts, Request};
use axum::http::{HeaderValue, header};
use axum::response::Response;
use fl_base::paths::DAEMON_SUBPROTOCOL;
use fl_base::{Abort, BoxFuture};
use futures_util::{SinkExt, StreamExt};
use tokio::time::{Instant, interval_at, sleep, timeout, timeout_at};

use crate::command_check::MAX_COMMAND_BYTES;
use crate::outbox::Outbox;
use crate::problem::{ProblemCode, problem};
use crate::request::is_web_socket;
use crate::server::Closing;

/// The daemon or the workspace goes away.
pub(crate) const GOING_AWAY: u16 = 1001;
/// The peer closed without a code.
const NO_STATUS: u16 = 1005;
/// The connection ended without a closing handshake.
const ABNORMAL: u16 = 1006;
/// A client this far behind is disconnected; it reconnects and resumes from its cursor.
const MAX_WAITING_BYTES: usize = 32 * 1024 * 1024;
/// A peer that is silent for this long, pings included, is gone.
const IDLE: Duration = Duration::from_secs(120);
const PING: Duration = Duration::from_secs(30);
/// How long the peer may take to answer a close frame.
const CLOSE_WAIT: Duration = Duration::from_secs(5);

/// The sending side of one WebSocket. Nothing here waits, so it can be used under a lock.
#[derive(Clone)]
pub struct Socket(Arc<Outbox<Message>>);

/// Receives what one WebSocket gets, one call at a time.
pub trait SocketHandler: Send {
    fn text(&mut self, text: &str);
    fn binary(&mut self, data: &[u8]);
    /// Something arrived, pings and their answers included.
    fn heard(&mut self) {}
    /// The last call, with the close code of the peer.
    fn closed(&mut self, code: u16);
}

/// Makes the handler once the connection is a WebSocket.
pub type OpenSocket = Box<dyn FnOnce(Socket) -> Box<dyn SocketHandler> + Send>;

impl Socket {
    pub fn text(&self, text: String) {
        let size = text.len();
        self.0.push(Message::Text(text.into()), size);
    }

    pub fn binary(&self, data: Vec<u8>) {
        let size = data.len();
        self.0.push(Message::Binary(data.into()), size);
    }

    /// Of these texts only the newest waits for a slow peer.
    pub fn level(&self, text: String) {
        self.0.level(Message::Text(text.into()));
    }

    /// Closes after what is already queued.
    pub fn close(&self, code: u16, reason: &'static str) {
        self.0.end(Some(Message::Close(Some(CloseFrame {
            code,
            reason: reason.into(),
        }))));
    }

    /// The first frames, however many they are.
    pub(crate) fn open(&self, frames: Vec<String>) {
        self.0.open(
            frames
                .into_iter()
                .map(|frame| Message::Text(frame.into()))
                .collect(),
        );
    }
}

/// The answer to a plain request on an address that speaks WebSocket.
pub fn upgrade_required(request: &Request) -> Option<Response> {
    if is_web_socket(request) {
        return None;
    }
    let detail = "this endpoint speaks WebSocket";
    Some(problem(
        426,
        ProblemCode::UpgradeRequired,
        detail,
        &[("upgrade", "websocket")],
        None,
    ))
}

/// Turns the request into a WebSocket. `cookie` is set by the answer. Of the offered protocols the
/// answer names only the version, never the one that carries the token.
pub fn upgrade(
    request: Request,
    cookie: Option<String>,
    open: OpenSocket,
) -> BoxFuture<'static, Response> {
    upgrade_limited(request, cookie, MAX_COMMAND_BYTES, open)
}

/// `upgrade` for a peer whose messages may be up to `max_bytes` long.
pub fn upgrade_limited(
    request: Request,
    cookie: Option<String>,
    max_bytes: usize,
    open: OpenSocket,
) -> BoxFuture<'static, Response> {
    Box::pin(async move {
        let (mut parts, _) = request.into_parts();
        let closing = parts.extensions.get::<Closing>();
        let stop = closing.map_or_else(Abort::new, |closing| closing.0.clone());
        let Ok(upgrade) = WebSocketUpgrade::from_request_parts(&mut parts, &()).await else {
            let detail = "WebSocket upgrade failed";
            return problem(400, ProblemCode::UpgradeFailed, detail, &[], None);
        };
        let mut response = upgrade
            .protocols([DAEMON_SUBPROTOCOL])
            .max_message_size(max_bytes)
            .max_frame_size(max_bytes)
            .on_upgrade(move |socket| run(socket, open, stop));
        if let Some(cookie) = cookie.and_then(|cookie| HeaderValue::from_str(&cookie).ok()) {
            response.headers_mut().insert(header::SET_COOKIE, cookie);
        }
        response
    })
}

async fn run(socket: WebSocket, open: OpenSocket, stop: Abort) {
    let outbox = Arc::new(Outbox::new(MAX_WAITING_BYTES));
    let mut handler = open(Socket(Arc::clone(&outbox)));
    let (mut sink, mut stream) = socket.split();
    let alive = Mutex::new(Instant::now());
    let seen = || *alive.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now();
    let deadline = || *alive.lock().unwrap_or_else(PoisonError::into_inner) + IDLE;

    let write = async {
        let mut ping = interval_at(Instant::now() + PING, PING);
        loop {
            let message = tokio::select! {
                message = outbox.next() => message,
                _ = ping.tick() => {
                    if sink.send(Message::Ping(Bytes::new())).await.is_err() {
                        return;
                    }
                    continue;
                }
            };
            let Some(message) = message else {
                sleep(CLOSE_WAIT).await;
                return;
            };
            if sink.send(message).await.is_err() {
                return;
            }
            // A slow peer answers a ping only after everything that was sent before it.
            seen();
        }
    };
    let read = async {
        loop {
            let message = match timeout_at(deadline(), stream.next()).await {
                Err(_) if deadline() > Instant::now() => continue,
                Err(_) | Ok(None | Some(Err(_))) => return ABNORMAL,
                Ok(Some(Ok(message))) => message,
            };
            seen();
            handler.heard();
            match message {
                Message::Close(frame) => return frame.map_or(NO_STATUS, |frame| frame.code),
                Message::Text(text) if !outbox.is_ended() => handler.text(&text),
                Message::Binary(data) if !outbox.is_ended() => handler.binary(&data),
                _ => {}
            }
        }
    };
    let code = tokio::select! {
        code = read => code,
        () = write => ABNORMAL,
        () = outbox.cut() => ABNORMAL,
        _ = stop.cancelled() => ABNORMAL,
    };
    outbox.end(None);
    handler.closed(code);
    if code != ABNORMAL {
        // Answers the close frame of the peer.
        let _ = timeout(CLOSE_WAIT, sink.close()).await;
    }
}
