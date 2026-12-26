//! A WebSocket to another computer, with the cookie and origin of this device.

use fl_base::Abort;
use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc;
use tokio_tungstenite::connect_async_with_config;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, WebSocketConfig};

use crate::pairing::device_headers;

/// The largest message another computer may send.
const MAX_MESSAGE: usize = 64 * 1024 * 1024;
const CLOSE_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// What happens on a socket; the channel ends when the socket does.
pub(crate) enum Event {
    Open,
    Text(String),
    Binary(Vec<u8>),
}

pub(crate) enum Outgoing {
    Text(String),
    Binary(Vec<u8>),
    Close(u16),
}

/// The sending side. Dropping every clone ends the socket without a closing handshake.
#[derive(Clone)]
pub(crate) struct PeerSocket {
    out: mpsc::UnboundedSender<Outgoing>,
    stop: Abort,
}

impl PeerSocket {
    pub(crate) fn send(&self, message: Outgoing) {
        let _ = self.out.send(message);
    }

    pub(crate) fn close(&self, code: u16) {
        self.send(Outgoing::Close(code));
    }

    /// Cuts the connection at once, without waiting for a network that may be gone.
    pub(crate) fn terminate(&self) {
        self.stop.cancel();
    }
}

pub(crate) fn peer_socket(
    origin: &str,
    path: &str,
    secret: &str,
) -> (PeerSocket, mpsc::UnboundedReceiver<Event>) {
    let url = format!("{}{path}", origin.replacen("http", "ws", 1));
    let headers = device_headers(origin, secret);
    let (out, mut outgoing) = mpsc::unbounded_channel();
    let (events, received) = mpsc::unbounded_channel();
    let stop = Abort::new();
    let stopped = stop.clone();
    // Installs the certificate provider that `wss` needs.
    let _ = crate::http::client();
    let session = async move {
        let Ok(mut request) = url.into_client_request() else {
            return;
        };
        for (name, value) in headers {
            if let Ok(value) = value.parse() {
                request.headers_mut().insert(name, value);
            }
        }
        let config = WebSocketConfig::default()
            .max_message_size(Some(MAX_MESSAGE))
            .max_frame_size(Some(MAX_MESSAGE));
        let Ok((stream, _)) = connect_async_with_config(request, Some(config), true).await else {
            return;
        };
        let (mut sink, mut source) = stream.split();
        let _ = events.send(Event::Open);
        let write = async {
            while let Some(message) = outgoing.recv().await {
                let message = match message {
                    Outgoing::Text(text) => Message::Text(text.into()),
                    Outgoing::Binary(data) => Message::Binary(data.into()),
                    Outgoing::Close(code) => {
                        let frame = CloseFrame {
                            code: CloseCode::from(code),
                            reason: "".into(),
                        };
                        let _ = sink.send(Message::Close(Some(frame))).await;
                        // The answer of the other side ends the reading half.
                        tokio::time::sleep(CLOSE_WAIT).await;
                        return;
                    }
                };
                if sink.send(message).await.is_err() {
                    return;
                }
            }
        };
        let read = async {
            while let Some(Ok(message)) = source.next().await {
                let event = match message {
                    Message::Text(text) => Event::Text(text.as_str().to_owned()),
                    Message::Binary(data) => Event::Binary(data.into()),
                    Message::Close(_) => break,
                    _ => continue,
                };
                if events.send(event).is_err() {
                    break;
                }
            }
            // Flushes the answer to a close frame.
            let _ = tokio::time::timeout(CLOSE_WAIT, source.next()).await;
        };
        tokio::select! {
            () = write => {}
            () = read => {}
        }
    };
    fl_base::task::spawn(
        "peer socket",
        Box::pin(async move {
            tokio::select! {
                biased;
                _ = stopped.cancelled() => {}
                () = session => {}
            }
        }),
    );
    (PeerSocket { out, stop }, received)
}
