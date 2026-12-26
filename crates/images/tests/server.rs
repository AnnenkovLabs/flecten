use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::Bytes;
use axum::extract::Request;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use fl_base::{Abort, Result};
use fl_images::{
    ContextOptions, ImageOutcome, ImageRequest, ImageService, ImageStep, generate_images,
};
use fl_proto::image_generation::{ImageProtocol, image_dialect_of};
use serde_json::Value;

pub const PNG: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+a6/8AAAAASUVORK5CYII=";

pub fn png() -> Vec<u8> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .decode(PNG)
        .expect("base64")
}

#[derive(Clone)]
pub struct Seen {
    pub method: String,
    pub path: String,
    pub headers: HeaderMap,
    pub body: Bytes,
}

impl Seen {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_default()
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|value| value.to_str().ok())
    }
}

pub struct Server {
    pub url: String,
    seen: Arc<Mutex<Vec<Seen>>>,
}

pub fn json(value: Value) -> Response {
    (
        [(header::CONTENT_TYPE, "application/json")],
        value.to_string(),
    )
        .into_response()
}

pub fn status(code: u16, value: Value) -> Response {
    let code = StatusCode::from_u16(code).expect("a status");
    (code, json(value)).into_response()
}

pub fn events(list: &[Value]) -> Response {
    let text: String = list
        .iter()
        .map(|event| format!("data: {event}\n\n"))
        .collect();
    (
        [(header::CONTENT_TYPE, "text/event-stream; charset=utf-8")],
        text,
    )
        .into_response()
}

impl Server {
    /// `route` gets the request and how many requests came before it; `/picture.png` is served.
    pub async fn new(route: impl Fn(&Seen, usize) -> Response + Send + Sync + 'static) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("a port");
        let url = format!("http://{}", listener.local_addr().expect("an address"));
        let seen = Arc::new(Mutex::new(Vec::<Seen>::new()));
        let log = Arc::clone(&seen);
        let route = Arc::new(route);
        let app = Router::new().fallback(move |request: Request| {
            let (log, route) = (Arc::clone(&log), Arc::clone(&route));
            async move {
                let (parts, body) = request.into_parts();
                let body = axum::body::to_bytes(body, usize::MAX)
                    .await
                    .unwrap_or_default();
                let entry = Seen {
                    method: parts.method.to_string(),
                    path: parts
                        .uri
                        .path_and_query()
                        .map(|p| p.to_string())
                        .unwrap_or_default(),
                    headers: parts.headers,
                    body,
                };
                let before = {
                    let mut log = log.lock().expect("the log");
                    log.push(entry.clone());
                    log.len() - 1
                };
                if entry.path == "/picture.png" {
                    return png().into_response();
                }
                // A route may wait; on a worker it would hold up the requests queued there.
                tokio::task::spawn_blocking(move || route(&entry, before))
                    .await
                    .expect("an answer")
            }
        });
        tokio::spawn(async move {
            axum::serve(listener, app).await.ok();
        });
        Self { url, seen }
    }

    pub fn seen(&self) -> Vec<Seen> {
        self.seen.lock().expect("the log").clone()
    }

    pub fn service(&self, protocol: ImageProtocol, id: &str, name: &str) -> ImageService {
        ImageService {
            id: id.to_owned(),
            name: name.to_owned(),
            protocol,
            dialect: image_dialect_of(id),
            base_url: self.url.clone(),
            api_key: Some("test-key".to_owned()),
            headers: Default::default(),
            proxy: None,
            timeout: Duration::from_millis(4_500),
            chat_model: None,
            workflow: None,
        }
    }
}

pub fn request() -> ImageRequest {
    ImageRequest {
        prompt: "A snow-covered mountain".to_owned(),
        model: "default".to_owned(),
        count: 1,
        ..ImageRequest::default()
    }
}

pub type Steps = Arc<Mutex<Vec<ImageStep>>>;

pub fn options(signal: Abort, steps: Steps) -> ContextOptions {
    ContextOptions {
        signal,
        proxy: None,
        network_problem: Arc::new(|_| None),
        report: Arc::new(move |step| steps.lock().expect("steps").push(step)),
    }
}

pub async fn run(request: &ImageRequest, service: &ImageService) -> Result<ImageOutcome> {
    generate_images(request, service, options(Abort::new(), Steps::default())).await
}
