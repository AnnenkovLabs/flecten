use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::http::{HeaderValue, header};
use axum::response::Response;
use fl_base::{hash, task};
use fl_ports::OnDrop;
use futures_util::stream;
use tokio::time::timeout;

use crate::event_ring::RingEntry;
use crate::outbox::Outbox;
use crate::wire;
use crate::workspace::{Resumption, Workspace, WorkspaceSink};
use crate::workspace_action::Connect;

/// Comment lines keep proxies and idle timers from closing a quiet stream.
pub const SSE_HEARTBEAT: Duration = Duration::from_secs(15);
/// A reader this many events behind is cut off; it reconnects with its last event id.
const MAX_WAITING_EVENTS: usize = 4_096;

struct EventSink {
    outbox: Arc<Outbox<String>>,
    epoch: String,
}

impl WorkspaceSink for EventSink {
    fn open(&self, start: &Resumption) {
        let Resumption {
            cursor,
            outcome,
            entries,
        } = start;
        let hello = wire::line(wire::stream_hello(&self.epoch, *cursor, *outcome));
        let hello = format!(
            "retry: 2000\n{}",
            wire::sse_message(&self.epoch, *cursor, &hello)
        );
        let missed = entries
            .iter()
            .map(|entry| wire::sse_message(&self.epoch, entry.cursor, &entry.line));
        self.outbox
            .open(std::iter::once(hello).chain(missed).collect());
    }

    fn deliver(&self, entry: &RingEntry) {
        self.outbox
            .push(wire::sse_message(&self.epoch, entry.cursor, &entry.line), 1);
    }

    fn live(&self, line: &str, level: bool) {
        let event = wire::sse_live(line);
        if level {
            self.outbox.level(event);
        } else {
            self.outbox.push(event, 1);
        }
    }

    fn close(&self, _: bool) {
        self.outbox.end(None);
    }
}

/// The events of a workspace as server-sent events, for clients that read with plain HTTP. The stream
/// opens with `stream.hello`; every relayed message carries its cursor as the event id, so
/// `Last-Event-ID` on a reconnect continues without a gap or says a reload is needed.
pub(crate) fn event_stream(
    workspace: &Arc<Workspace>,
    epoch: &str,
    after: Option<&str>,
    heartbeat: Duration,
    client_id: Option<String>,
    connect: Option<Connect>,
) -> Response {
    let outbox = Arc::new(Outbox::new(MAX_WAITING_EVENTS));
    let client_id = client_id.unwrap_or_else(|| format!("sse-{}", hash::uuid()));
    let local = connect.is_none();
    let closer = Arc::clone(&outbox);
    let connection = connect.map(|connect| connect(Box::new(move || closer.end(None))));
    let sink = EventSink {
        outbox: Arc::clone(&outbox),
        epoch: epoch.to_owned(),
    };
    let attachment = workspace.attach(&client_id, local, after, Arc::new(sink));
    let watched = Arc::clone(&outbox);
    // On its own, because a body whose reader is stuck is not asked for anything.
    task::spawn(
        "event stream",
        Box::pin(async move {
            watched.ended().await;
            drop(connection);
            drop(attachment);
        }),
    );
    let reader = Arc::clone(&outbox);
    let gone = OnDrop::new(Box::new(move || reader.end(None)));
    let events = stream::unfold((outbox, gone), move |(outbox, gone)| async move {
        let text = match timeout(heartbeat, outbox.next()).await {
            Ok(event) => event?,
            Err(_) => ": ping\n\n".to_owned(),
        };
        Some((Ok::<_, Infallible>(Bytes::from(text)), (outbox, gone)))
    });
    let mut response = Response::new(Body::from_stream(events));
    let headers = response.headers_mut();
    let kind = HeaderValue::from_static("text/event-stream; charset=utf-8");
    headers.insert(header::CONTENT_TYPE, kind);
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert("x-accel-buffering", HeaderValue::from_static("no"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}
