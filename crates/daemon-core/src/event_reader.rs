use axum::body::{Body, BodyDataStream};
use fl_base::strings::Utf8Decoder;
use fl_base::{BoxFuture, Error, Result, codes};
use fl_ports::OnDrop;
use futures_util::StreamExt;

/// One event of a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamEvent {
    /// Cursor of the event as `<epoch>-<n>`.
    pub id: Option<String>,
    /// One JSON document.
    pub data: String,
}

/// Reads the events of a workspace; dropping it closes the stream.
pub struct EventReader {
    chunks: BodyDataStream,
    decoder: Utf8Decoder,
    buffer: String,
    _connection: OnDrop,
}

impl EventReader {
    pub(crate) fn new(body: Body, connection: OnDrop) -> Self {
        Self {
            chunks: body.into_data_stream(),
            decoder: Utf8Decoder::new(),
            buffer: String::new(),
            _connection: connection,
        }
    }

    /// The next event, or nothing when the stream has ended.
    pub fn next_event(&mut self) -> BoxFuture<'_, Result<Option<StreamEvent>>> {
        Box::pin(async move {
            loop {
                while let Some(end) = self.buffer.find("\n\n") {
                    let block: String = self.buffer.drain(..end + 2).collect();
                    if let Some(event) = parse_event(&block) {
                        return Ok(Some(event));
                    }
                }
                let Some(chunk) = self.chunks.next().await else {
                    return Ok(None);
                };
                let chunk = chunk.map_err(|error| Error::new(codes::IO, error.to_string()))?;
                self.buffer.push_str(&self.decoder.push(&chunk));
            }
        })
    }
}

/// Reads one server-sent event; comments and fields other than id and data are skipped.
fn parse_event(block: &str) -> Option<StreamEvent> {
    let values = |name: &'static str| {
        block
            .split('\n')
            .filter_map(move |line| line.strip_prefix(name))
    };
    let data: Vec<&str> = values("data: ").collect();
    if data.is_empty() {
        return None;
    }
    Some(StreamEvent {
        id: values("id: ").next_back().map(str::to_owned),
        data: data.join("\n"),
    })
}
