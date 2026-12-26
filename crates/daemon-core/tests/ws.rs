//! The client side of a workspace socket.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::stream::SplitSink;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio::sync::watch;
use tokio::time::{sleep, timeout};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::handshake::client::Response;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::{Error, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

use crate::support::Daemon;

pub struct Ws {
    out: SplitSink<WebSocketStream<MaybeTlsStream<TcpStream>>, Message>,
    /// Every frame, in the order they came.
    frames: Arc<Mutex<Vec<Value>>>,
    closed: watch::Receiver<Option<u16>>,
    pub response: Response,
}

/// Opens `path` with these headers, or gives the status of the refusal.
pub async fn connect(
    address: SocketAddr,
    path: &str,
    headers: &[(&'static str, &str)],
) -> Result<Ws, u16> {
    let mut request = format!("ws://{address}{path}")
        .into_client_request()
        .unwrap();
    for (name, value) in headers {
        request.headers_mut().insert(*name, value.parse().unwrap());
    }
    let (socket, response) = connect_async(request).await.map_err(|error| match error {
        Error::Http(response) => response.status().as_u16(),
        other => panic!("{other}"),
    })?;
    let (out, mut incoming) = socket.split();
    let frames: Arc<Mutex<Vec<Value>>> = Arc::default();
    let (close, closed) = watch::channel(None);
    let received = Arc::clone(&frames);
    tokio::spawn(async move {
        let mut code = 1006;
        while let Some(Ok(message)) = incoming.next().await {
            match message {
                Message::Text(text) => received
                    .lock()
                    .unwrap()
                    .push(serde_json::from_str(&text).unwrap()),
                Message::Close(frame) => code = frame.map_or(1005, |frame| frame.code.into()),
                _ => {}
            }
        }
        close.send_replace(Some(code));
    });
    Ok(Ws {
        out,
        frames,
        closed,
        response,
    })
}

/// The socket of a workspace, open and greeted. `query` begins with `?` or is empty.
pub async fn open(daemon: &Daemon, id: &str, query: &str) -> Ws {
    let protocols = format!("flecten.v1, flecten.bearer.{}", daemon.token);
    let path = format!("/v1/workspaces/{id}/socket{query}");
    let headers = [("sec-websocket-protocol", protocols.as_str())];
    let mut ws = connect(daemon.server.address(), &path, &headers)
        .await
        .unwrap();
    ws.message("stream.hello", |message| message["type"] == "stream.hello")
        .await;
    ws
}

impl Ws {
    pub fn frames(&self) -> Vec<Value> {
        self.frames.lock().unwrap().clone()
    }

    pub fn hello(&self) -> Value {
        self.frames()[0]["message"].clone()
    }

    /// What the client saw after the greeting: the id of a reply, the text of an event, or the type.
    pub fn seen(&self) -> Vec<String> {
        let name = |frame: &Value| {
            let message = &frame["message"];
            ["requestId", "text", "type"]
                .iter()
                .find_map(|key| message[*key].as_str())
                .unwrap()
                .to_owned()
        };
        self.frames().iter().skip(1).map(name).collect()
    }

    /// The first frame whose message matches, now or within five seconds.
    pub async fn frame(&mut self, what: &str, matches: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..500 {
            if let Some(frame) = self
                .frames()
                .into_iter()
                .find(|frame| matches(&frame["message"]))
            {
                return frame;
            }
            sleep(Duration::from_millis(10)).await;
        }
        panic!("never: {what} in {:?}", self.frames());
    }

    pub async fn message(&mut self, what: &str, matches: impl Fn(&Value) -> bool) -> Value {
        self.frame(what, matches).await["message"].take()
    }

    /// The answer to a request.
    pub async fn answer(&mut self, id: &str) -> Value {
        self.message(id, |message| message["requestId"] == id).await
    }

    pub async fn send(&mut self, command: Value) {
        self.send_text(&json!({ "command": command }).to_string())
            .await;
    }

    pub async fn send_text(&mut self, text: &str) {
        self.out.send(Message::Text(text.into())).await.unwrap();
    }

    pub async fn send_binary(&mut self, data: &[u8]) {
        self.out
            .send(Message::Binary(data.to_vec().into()))
            .await
            .unwrap();
    }

    /// Closes with a code and waits until the connection is over.
    pub async fn close(mut self, code: u16) {
        let frame = CloseFrame {
            code: code.into(),
            reason: "".into(),
        };
        self.out.send(Message::Close(Some(frame))).await.unwrap();
        self.closed().await;
    }

    /// The close code of the daemon.
    pub async fn closed(&mut self) -> u16 {
        let closed = self.closed.wait_for(Option::is_some);
        timeout(Duration::from_secs(5), closed)
            .await
            .expect("a closed socket")
            .unwrap()
            .unwrap()
    }
}
