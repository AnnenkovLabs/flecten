//! One TCP connection carried over a WebSocket, the same code at both ends.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use fl_base::Abort;
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{Notify, mpsc};

/// Bytes one side may send before the other says its TCP took them: backpressure through any
/// tunnel.
const WINDOW: u64 = 1024 * 1024;

/// The WebSocket side. Binary frames are the bytes of the connection, text frames control it.
pub(crate) trait PipeLink: Send + Sync {
    fn text(&self, text: String);
    fn binary(&self, data: Vec<u8>);
    fn close(&self);
}

enum Incoming {
    Data(Vec<u8>),
    End,
}

#[derive(Default)]
struct Window {
    unacked: AtomicU64,
    acked: Notify,
}

/// The end of one direction travels as `{"end":true}`, so half open connections work.
pub(crate) struct Pipe {
    inbox: mpsc::UnboundedSender<Incoming>,
    window: Arc<Window>,
    ended: AtomicBool,
    cut: Abort,
    link: Arc<dyn PipeLink>,
}

enum Control {
    Ack(u64),
    End,
}

fn control(text: &str) -> Option<Control> {
    let Value::Object(fields) = serde_json::from_str(text).ok()? else {
        return None;
    };
    if fields.len() != 1 {
        return None;
    }
    if let Some(ack) = fields.get("ack") {
        return ack.as_u64().filter(|ack| *ack > 0).map(Control::Ack);
    }
    (fields.get("end") == Some(&Value::Bool(true))).then_some(Control::End)
}

impl Pipe {
    pub(crate) fn message_binary(&self, data: &[u8]) {
        let _ = self.inbox.send(Incoming::Data(data.to_vec()));
    }

    pub(crate) fn message_text(&self, text: &str) {
        match control(text) {
            None => self.link.close(),
            Some(Control::Ack(bytes)) => {
                let _ =
                    self.window
                        .unacked
                        .try_update(Ordering::SeqCst, Ordering::SeqCst, |held| {
                            Some(held.saturating_sub(bytes))
                        });
                self.window.acked.notify_one();
            }
            Some(Control::End) => {
                self.ended.store(true, Ordering::SeqCst);
                let _ = self.inbox.send(Incoming::End);
            }
        }
    }

    /// The link is gone. After an orderly end the last bytes are still on their way into the
    /// socket.
    pub(crate) fn closed(&self) {
        if !self.ended.load(Ordering::SeqCst) {
            self.cut.cancel();
        }
    }
}

pub(crate) fn pipe(tcp: TcpStream, link: Arc<dyn PipeLink>) -> Pipe {
    let (inbox, mut incoming) = mpsc::unbounded_channel();
    let window = Arc::new(Window::default());
    let cut = Abort::new();
    let (held, stop, out) = (Arc::clone(&window), cut.clone(), Arc::clone(&link));
    fl_base::task::spawn(
        "port pipe",
        Box::pin(async move {
            let (mut source, mut sink) = tcp.into_split();
            let read = async {
                let mut buffer = vec![0; 64 * 1024];
                loop {
                    while held.unacked.load(Ordering::SeqCst) >= WINDOW {
                        held.acked.notified().await;
                    }
                    let length = source.read(&mut buffer).await?;
                    if length == 0 {
                        out.text(r#"{"end":true}"#.to_owned());
                        return Ok::<(), std::io::Error>(());
                    }
                    held.unacked.fetch_add(length as u64, Ordering::SeqCst);
                    out.binary(buffer[..length].to_vec());
                }
            };
            let write = async {
                while let Some(message) = incoming.recv().await {
                    match message {
                        Incoming::Data(data) => {
                            sink.write_all(&data).await?;
                            out.text(format!("{{\"ack\":{}}}", data.len()));
                        }
                        Incoming::End => break,
                    }
                }
                sink.shutdown().await
            };
            let both = async { tokio::try_join!(read, write) };
            tokio::select! {
                _ = both => out.close(),
                _ = stop.cancelled() => {}
            }
        }),
    );
    Pipe {
        inbox,
        window,
        ended: AtomicBool::new(false),
        cut,
        link,
    }
}
