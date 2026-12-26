use std::sync::{Arc, Mutex};

use fl_base::Error;
use fl_config::HarnessConfig;
use fl_events::event::Event;
use fl_observability::Env;
use fl_ports::{ProviderFailure, TelemetryFacts, TelemetrySource};
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

pub struct Source(pub Mutex<HarnessConfig>);

impl TelemetrySource for Source {
    fn config(&self) -> Arc<HarnessConfig> {
        Arc::new(self.0.lock().unwrap().clone())
    }

    fn facts(&self) -> Option<TelemetryFacts> {
        None
    }

    fn provider_failure(&self, _: &Error) -> Option<ProviderFailure> {
        None
    }
}

pub fn env(pairs: &[(&str, &str)]) -> Env {
    let pairs: Vec<(String, String)> = pairs
        .iter()
        .map(|(k, v)| ((*k).into(), (*v).into()))
        .collect();
    Arc::new(move |name| {
        pairs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.clone())
    })
}

pub fn event(value: Value) -> Event {
    Event::parse(value).expect("a valid event")
}

/// A local endpoint that answers every request with `status` and keeps the bodies.
pub async fn server(status: u16) -> (String, Arc<Mutex<Vec<Value>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let bodies = Arc::new(Mutex::new(Vec::new()));
    let seen = bodies.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut data = Vec::new();
            let mut chunk = [0; 4096];
            let body = loop {
                let read = stream.read(&mut chunk).await.unwrap_or(0);
                data.extend_from_slice(&chunk[..read]);
                let text = String::from_utf8_lossy(&data);
                if let Some((head, body)) = text.split_once("\r\n\r\n") {
                    let length = head.lines().find_map(|line| {
                        line.to_lowercase()
                            .strip_prefix("content-length:")?
                            .trim()
                            .parse()
                            .ok()
                    });
                    if body.len() >= length.unwrap_or(0) {
                        break body.to_owned();
                    }
                }
                if read == 0 {
                    break String::new();
                }
            };
            seen.lock()
                .unwrap()
                .push(serde_json::from_str(&body).unwrap_or(Value::Null));
            let reply =
                format!("HTTP/1.1 {status} X\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
            let _ = stream.write_all(reply.as_bytes()).await;
        }
    });
    (url, bodies)
}
