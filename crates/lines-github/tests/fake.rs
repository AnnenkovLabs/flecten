//! A GitHub that answers from a table of routes and notes what it was sent.

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::IntoResponse;
use serde_json::{Value, json};
use tokio::net::TcpListener;

use crate::support::lock;

/// Method and path without query, status, body. The last added one wins.
type Routes = Vec<(&'static str, String, u16, Value)>;

#[derive(Default)]
pub struct State {
    pub routes: Routes,
    pub sent: Vec<(String, String, Value)>,
    /// The addresses asked for, with their query.
    pub asked: Vec<String>,
    /// The permission that GitHub names when it answers 403.
    pub accepted: &'static str,
    /// Requests that were answered with "not modified".
    pub unchanged: usize,
}

#[derive(Clone, Default)]
pub struct Fake {
    pub state: Arc<Mutex<State>>,
    pub url: String,
}

pub const REPO: &str = "acme/widgets";

impl Fake {
    pub fn on(&self, method: &'static str, path: &str, status: u16, body: Value) {
        let route = (method, path.to_owned(), status, body);
        lock(&self.state).routes.push(route);
    }

    pub fn sent(&self, method: &str, path: &str) -> Vec<Value> {
        let state = lock(&self.state);
        let found = state.sent.iter().filter(|s| s.0 == method && s.1 == path);
        found.map(|s| s.2.clone()).collect()
    }

    pub async fn start() -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let fake = Fake {
            url: format!("http://{}", listener.local_addr().unwrap()),
            ..Fake::default()
        };
        let state = fake.state.clone();
        let app = Router::new().fallback(
            move |method: Method, uri: Uri, head: HeaderMap, body: String| {
                let state = state.clone();
                async move {
                    let mut state = lock(&state);
                    let body = serde_json::from_str(&body).unwrap_or(Value::Null);
                    let (method, path) = (method.to_string(), uri.path().to_owned());
                    state.sent.push((method.clone(), path.clone(), body));
                    state.asked.push(uri.to_string());
                    let found = state
                        .routes
                        .iter()
                        .rev()
                        .find(|r| r.0 == method && r.1 == path);
                    let (status, body) = match found {
                        Some(route) => (route.2, route.3.clone()),
                        None => (404, json!({ "message": "Not Found" })),
                    };
                    let status = StatusCode::from_u16(status).unwrap();
                    let body = body.to_string();
                    let tag = format!("\"{}\"", fl_base::hash::sha256_hex(body.as_bytes()));
                    if head
                        .get("if-none-match")
                        .is_some_and(|known| *known == *tag)
                    {
                        state.unchanged += 1;
                        return StatusCode::NOT_MODIFIED.into_response();
                    }
                    let json = [
                        ("content-type", "application/json"),
                        ("x-accepted-github-permissions", state.accepted),
                        ("etag", &tag),
                    ];
                    (status, json, body).into_response()
                }
            },
        );
        tokio::spawn(async move { axum::serve(listener, app).await });
        fake
    }
}

pub fn issue(number: i64, author: &str, title: &str) -> Value {
    json!({
        "number": number, "title": title, "body": "It breaks.", "state": "open",
        "html_url": format!("https://github.com/{REPO}/issues/{number}"),
        "user": { "login": author }, "labels": [],
        "created_at": "2100-01-01T00:00:00Z", "updated_at": "2100-01-01T00:00:00Z",
    })
}

pub fn comment(id: i64, author: &str, body: &str) -> Value {
    json!({
        "id": id, "body": body, "user": { "login": author },
        "html_url": format!("https://github.com/{REPO}/issues/7#c{id}"),
        "created_at": "2100-01-01T00:00:00Z", "updated_at": "2100-01-01T00:00:00Z",
        "issue_url": format!("https://api.github.com/repos/{REPO}/issues/7"),
    })
}
