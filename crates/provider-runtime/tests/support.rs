//! A local server that records what it gets.

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Bytes;
use axum::http::{HeaderMap, Uri, header};
use axum::response::{IntoResponse, Response};
use fl_base::{Abort, Result};
use fl_config::{HarnessConfig, ProviderConfig};
use fl_events::Message;
use fl_events::provider::{ModelEvent, ModelRequest};
use fl_ports::ModelProvider;
use futures_util::StreamExt;
use serde_json::{Value, json};

#[derive(Clone)]
pub struct Seen {
    pub path: String,
    pub headers: HeaderMap,
    pub body: String,
}

impl Seen {
    pub fn header(&self, name: &str) -> &str {
        let value = self.headers.get(name);
        value
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
    }

    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_default()
    }
}

pub type Log = Arc<Mutex<Vec<Seen>>>;

pub async fn serve(respond: Arc<dyn Fn(&Seen) -> Response + Send + Sync>) -> (String, Log) {
    let log = Log::default();
    let seen = Arc::clone(&log);
    let app = Router::new().fallback(move |uri: Uri, headers: HeaderMap, body: Bytes| {
        let call = Seen {
            path: uri.path().to_owned(),
            headers,
            body: String::from_utf8_lossy(&body).into_owned(),
        };
        let answer = respond(&call);
        seen.lock().unwrap().push(call);
        async move { answer }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    (format!("http://{address}"), log)
}

pub fn events(frames: &[Value]) -> Response {
    let body: String = frames
        .iter()
        .map(|frame| format!("data: {frame}\n\n"))
        .collect();
    ([(header::CONTENT_TYPE, "text/event-stream")], body).into_response()
}

pub fn chat_answer() -> Response {
    let frame = json!({"choices": [{"delta": {"content": "OK"}, "finish_reason": "stop"}]});
    let body = format!("data: {frame}\n\ndata: [DONE]\n\n");
    ([(header::CONTENT_TYPE, "text/event-stream")], body).into_response()
}

pub fn config(id: &str, model: &str, providers: Value) -> HarnessConfig {
    let mut config = fl_config::default_config();
    config.provider = id.to_owned();
    config.model = model.to_owned();
    config.providers = providers
        .as_object()
        .unwrap()
        .iter()
        .map(|(id, value)| {
            let provider: ProviderConfig = serde_json::from_value(value.clone()).unwrap();
            (id.clone(), provider)
        })
        .collect();
    config
}

pub fn request(model: &str) -> ModelRequest {
    ModelRequest {
        model: model.to_owned(),
        system: "system".to_owned(),
        messages: vec![Message::user("hi".to_owned())].into(),
        max_tokens: 1_000,
        ..ModelRequest::default()
    }
}

pub async fn collect(
    provider: &Arc<dyn ModelProvider>,
    request: ModelRequest,
) -> Result<Vec<ModelEvent>> {
    let stream = provider.stream(request, Abort::new(), None);
    stream.collect::<Vec<_>>().await.into_iter().collect()
}

pub fn text(events: &[ModelEvent]) -> String {
    let delta = |event: &ModelEvent| match event {
        ModelEvent::Text { delta } => Some(delta.clone()),
        _ => None,
    };
    events.iter().filter_map(delta).collect()
}
