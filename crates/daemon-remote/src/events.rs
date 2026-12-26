//! Server-sent events of the remote state for this computer's own windows.

use std::convert::Infallible;
use std::sync::Mutex;

use axum::body::Body;
use axum::http::{HeaderValue, header};
use axum::response::Response;
use fl_daemon_core::SSE_HEARTBEAT;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

use crate::http::lock;

#[derive(Default)]
pub(crate) struct Streams(Mutex<Vec<UnboundedSender<String>>>);

impl Streams {
    pub(crate) fn is_empty(&self) -> bool {
        let mut streams = lock(&self.0);
        streams.retain(|stream| !stream.is_closed());
        streams.is_empty()
    }

    pub(crate) fn send(&self, data: &str) {
        let text = format!("data: {data}\n\n");
        lock(&self.0).retain(|stream| stream.send(text.clone()).is_ok());
    }

    /// A new stream that starts with `data`.
    pub(crate) fn open(&self, data: &str) -> Response {
        let (send, receive) = unbounded_channel();
        let _ = send.send(format!("data: {data}\n\n"));
        lock(&self.0).push(send);
        let start = tokio::time::Instant::now() + SSE_HEARTBEAT;
        let pings = tokio::time::interval_at(start, SSE_HEARTBEAT);
        let body =
            futures_util::stream::unfold((receive, pings), |(mut receive, mut pings)| async move {
                let text = tokio::select! {
                    text = receive.recv() => text?,
                    _ = pings.tick() => ": ping\n\n".to_owned(),
                };
                Some((Ok::<_, Infallible>(text), (receive, pings)))
            });
        let mut response = Response::new(Body::from_stream(body));
        let headers = response.headers_mut();
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/event-stream"),
        );
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        response
    }

    /// Ends every stream.
    pub(crate) fn close(&self) {
        lock(&self.0).clear();
    }
}
