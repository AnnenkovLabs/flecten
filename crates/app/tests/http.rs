//! A service on this computer that answers any request, not only those for a model.

use std::path::Path;
use std::sync::{Arc, Mutex};

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

use crate::provider::Provider;

#[derive(Clone)]
pub struct Request {
    /// The method and the address, such as `GET /v1/models`.
    pub line: String,
    /// The other lines of the head, with lower-case names.
    pub head: Vec<String>,
    pub body: String,
}

impl Request {
    pub fn header(&self, name: &str) -> &str {
        let find = |line: &String| line.starts_with(&format!("{name}: "));
        let line = self.head.iter().find(|line| find(line));
        line.map_or("", |line| &line[name.len() + 2..])
    }
}

/// The status, the content type and the body of an answer; none keeps the caller waiting.
pub type Answer = Option<(u16, &'static str, String)>;

pub fn json(value: &serde_json::Value) -> Answer {
    Some((200, "application/json", value.to_string()))
}

/// A model that says "OK".
pub fn says_ok() -> Answer {
    let chunk = r#"{"choices":[{"index":0,"delta":{"content":"OK"},"finish_reason":"stop"}]}"#;
    Some((
        200,
        "text/event-stream",
        format!("data: {chunk}\n\ndata: [DONE]\n\n"),
    ))
}

pub struct Service {
    pub origin: String,
    pub seen: Arc<Mutex<Vec<Request>>>,
}

impl Service {
    pub fn seen(&self) -> Vec<Request> {
        self.seen.lock().unwrap().clone()
    }

    /// The same service as the usual provider of a home.
    pub fn provider(&self) -> Provider {
        Provider {
            url: format!("{}/v1", self.origin),
            requests: Arc::default(),
            paths: Arc::default(),
        }
    }

    /// Sends every request for another computer here, so that none leaves this one.
    pub fn instead_of_the_net(&self) -> [(&'static str, &Path); 2] {
        [
            ("HTTPS_PROXY", Path::new(&self.origin)),
            ("NO_PROXY", Path::new("127.0.0.1")),
        ]
    }
}

pub async fn serve(answer: impl Fn(&Request) -> Answer + Send + Sync + 'static) -> Service {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::<Mutex<Vec<Request>>>::default();
    let (log, answer) = (seen.clone(), Arc::new(answer));
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let (log, answer) = (log.clone(), answer.clone());
            tokio::spawn(async move {
                let mut stream = BufReader::new(stream);
                let mut lines = Vec::new();
                loop {
                    let mut line = String::new();
                    if stream.read_line(&mut line).await.unwrap_or(0) == 0 {
                        return;
                    }
                    match line.trim_end() {
                        "" => break,
                        line => lines.push(line.to_owned()),
                    }
                }
                let line = lines.remove(0).trim_end_matches(" HTTP/1.1").to_owned();
                let lower = |line: String| match line.split_once(": ") {
                    Some((name, value)) => format!("{}: {value}", name.to_ascii_lowercase()),
                    None => line,
                };
                let head = lines.into_iter().map(lower).collect();
                let mut request = Request {
                    line,
                    head,
                    body: String::new(),
                };
                let mut body = vec![0; request.header("content-length").parse().unwrap_or(0)];
                stream.read_exact(&mut body).await.unwrap();
                request.body = String::from_utf8_lossy(&body).into_owned();
                log.lock().unwrap().push(request.clone());
                let Some((status, kind, body)) = answer(&request) else {
                    return std::future::pending().await;
                };
                let head = format!(
                    "HTTP/1.1 {status} X\r\ncontent-type: {kind}\r\ncontent-length: {}\r\n\
                     connection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all((head + &body).as_bytes()).await;
                let _ = stream.shutdown().await;
            });
        }
    });
    Service { origin, seen }
}
