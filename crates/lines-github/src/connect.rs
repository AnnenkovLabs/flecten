//! The manifest flow: one loopback page that sends the person to GitHub, closed after the redirect
//! or ten minutes.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::Query;
use axum::http::{StatusCode, Uri, header};
use axum::response::{Html, IntoResponse, Response};
use fl_base::{Abort, BoxFuture, Error, Result, hash, strings, task, utf16};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::net::TcpListener;

use crate::crypto::{HOOK, KEY};
use crate::http::Call;
use crate::hub::Hub;
use crate::lock;
use crate::permissions::manifest_permissions;
use crate::store::AppRecord;

const HOMEPAGE: &str = "https://github.com/AnnenkovLabs/flecten";
const EVENTS: [&str; 5] = [
    "issue_comment",
    "pull_request_review_comment",
    "issues",
    "pull_request",
    "check_run",
];

fn html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn manifest(name: &str, port: u16, hook: Option<&str>) -> Value {
    json!({
        "name": name,
        "url": HOMEPAGE,
        "redirect_url": format!("http://127.0.0.1:{port}/github/created"),
        "public": false,
        "hook_attributes": match hook {
            Some(url) => json!({ "url": url, "active": true }),
            None => json!({ "url": "https://example.com/flecten-unused", "active": false }),
        },
        "default_permissions": manifest_permissions(),
        "default_events": if hook.is_some() { &EVENTS[..] } else { &[] },
    })
}

#[derive(Deserialize)]
struct Conversion {
    id: i64,
    slug: String,
    pem: String,
    webhook_secret: Option<String>,
}

impl Hub {
    /// Exchanges the manifest code for the App's credentials.
    async fn created(&self, code: &str) -> Result<String> {
        let path = format!(
            "/app-manifests/{}/conversions",
            strings::encode_uri_component(code)
        );
        let call = Call {
            body: Some(json!({})),
            ..Call::default()
        };
        let reply = self.app.api.send("POST", &path, "", call).await?;
        let made: Conversion = reply
            .json()?
            .ok_or_else(|| Error::invalid("GitHub gave no App."))?;
        let secrets = [
            (KEY.to_owned(), made.pem),
            (HOOK.to_owned(), made.webhook_secret.unwrap_or_default()),
        ];
        let secrets = secrets.into_iter().collect();
        fl_config::save_secrets(&self.app.profile, secrets, Vec::new()).await?;
        self.app.init().await?;
        self.app.store.data().app = Some(AppRecord {
            id: made.id,
            bot_login: format!("{}[bot]", made.slug),
            slug: made.slug.clone(),
            permissions: None,
        });
        self.app.store.save().await?;
        self.changed();
        Ok(made.slug)
    }

    /// Starts the page and gives its address.
    pub(crate) fn connect(self: &Arc<Self>) -> BoxFuture<'static, Result<String>> {
        let hub = self.clone();
        Box::pin(async move {
            let stop = Abort::timeout(Duration::from_secs(600));
            if let Some(old) = lock(&hub.app.listener).replace(stop.clone()) {
                old.cancel();
            }
            let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
            let port = listener.local_addr()?.port();
            let state = hash::uuid();
            let name = format!("Flecten {}", utf16::head(&hash::uuid(), 4));
            let page = {
                let (hub, state, stop) = (hub.clone(), state.clone(), stop.clone());
                move |uri: Uri, Query(query): Query<HashMap<String, String>>| {
                    let (hub, state, stop) = (hub.clone(), state.clone(), stop.clone());
                    let name = name.clone();
                    async move { answer(hub, &name, port, &state, uri.path(), query, stop).await }
                }
            };
            let app = Router::new().fallback(page);
            task::spawn(
                "lines.github.connect",
                Box::pin(async move {
                    let stopped = stop.cancelled();
                    let shutdown = async move {
                        stopped.await;
                    };
                    let _ = axum::serve(listener, app)
                        .with_graceful_shutdown(shutdown)
                        .await;
                }),
            );
            Ok(format!("http://127.0.0.1:{port}/start?state={state}"))
        })
    }
}

async fn answer(
    hub: Arc<Hub>,
    name: &str,
    port: u16,
    state: &str,
    path: &str,
    query: HashMap<String, String>,
    stop: Abort,
) -> Response {
    let missing = || (StatusCode::NOT_FOUND, "Not found").into_response();
    if query.get("state").map(String::as_str) != Some(state) {
        return missing();
    }
    if path == "/start" {
        let manifest = manifest(name, port, hub.app.hook().as_deref()).to_string();
        return Html(format!(
            "<!doctype html><title>Flecten</title><p>Opening GitHub</p><form id=\"f\" method=\"post\" action=\"https://github.com/settings/apps/new?state={state}\"><input type=\"hidden\" name=\"manifest\" value=\"{}\"></form><script>document.getElementById(\"f\").submit()</script>",
            html(&manifest)
        ))
        .into_response();
    }
    let code = query
        .get("code")
        .filter(|code| (1..=200).contains(&utf16::len(code)));
    let Some(code) = code.filter(|_| path == "/github/created") else {
        return missing();
    };
    let response = match hub.created(code).await {
        Ok(slug) => {
            let to = format!("https://github.com/apps/{slug}/installations/new");
            (StatusCode::FOUND, [(header::LOCATION, to)]).into_response()
        }
        Err(_) => (
            StatusCode::BAD_GATEWAY,
            "Flecten could not finish connecting. Close this tab and try again.",
        )
            .into_response(),
    };
    // The answer that is being written still reaches the browser.
    stop.cancel();
    response
}
