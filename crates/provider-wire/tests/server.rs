//! A small HTTP server that can also misbehave.

use std::sync::{Arc, Mutex};

use fl_base::task;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

pub enum Reply {
    /// Status, headers and a whole body. The connection stays open.
    Whole(u16, &'static [(&'static str, &'static str)], String),
    /// A part of a body, then silence.
    Stall(&'static str),
    /// A part of a body, then the end of the connection.
    Break(&'static str),
    Silence,
}

#[derive(Default)]
struct Seen {
    requests: Vec<String>,
    connections: usize,
}

pub struct Server {
    pub url: String,
    seen: Arc<Mutex<Seen>>,
    work: JoinHandle<()>,
}

impl Server {
    pub async fn new(reply: fn(&str) -> Reply) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let url = format!("http://{}", listener.local_addr().expect("an address"));
        let seen = Arc::new(Mutex::new(Seen::default()));
        let shared = Arc::clone(&seen);
        let accept = async move {
            while let Ok((socket, _)) = listener.accept().await {
                shared.lock().expect("seen").connections += 1;
                let seen = Arc::clone(&shared);
                task::spawn("test connection", Box::pin(serve(socket, seen, reply)));
            }
        };
        Self {
            url,
            seen,
            work: task::spawn("test server", Box::pin(accept)),
        }
    }

    pub fn requests(&self) -> Vec<String> {
        self.seen.lock().expect("seen").requests.clone()
    }

    pub fn connections(&self) -> usize {
        self.seen.lock().expect("seen").connections
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.work.abort();
    }
}

async fn read_request(socket: &mut TcpStream) -> Option<String> {
    let mut bytes = Vec::new();
    loop {
        let text = String::from_utf8_lossy(&bytes);
        if let Some((head, body)) = text.split_once("\r\n\r\n") {
            let length = head.lines().find_map(|line| {
                let (name, value) = line.split_once(": ")?;
                name.eq_ignore_ascii_case("content-length")
                    .then(|| value.parse().ok())?
            });
            if body.len() >= length.unwrap_or(0) {
                return Some(text.into_owned());
            }
        }
        if socket.read_buf(&mut bytes).await.ok()? == 0 {
            return None;
        }
    }
}

async fn serve(mut socket: TcpStream, seen: Arc<Mutex<Seen>>, reply: fn(&str) -> Reply) {
    while let Some(request) = read_request(&mut socket).await {
        seen.lock().expect("seen").requests.push(request.clone());
        let (text, is_whole, is_broken) = match reply(&request) {
            Reply::Whole(status, headers, body) => {
                let headers: String = headers
                    .iter()
                    .map(|(name, value)| format!("{name}: {value}\r\n"))
                    .collect();
                let length = body.len();
                let head =
                    format!("HTTP/1.1 {status} X\r\n{headers}content-length: {length}\r\n\r\n");
                (head + &body, true, false)
            }
            Reply::Stall(body) => (partial(body), false, false),
            Reply::Break(body) => (partial(body), false, true),
            Reply::Silence => (String::new(), false, false),
        };
        if socket.write_all(text.as_bytes()).await.is_err() || is_broken {
            return;
        }
        if !is_whole {
            // The client ends the connection when it has waited enough.
            let _ = socket.read_u8().await;
            return;
        }
    }
}

fn partial(body: &str) -> String {
    format!("HTTP/1.1 200 X\r\ncontent-length: 1000\r\n\r\n{body}")
}
