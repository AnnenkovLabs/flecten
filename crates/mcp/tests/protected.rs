//! Servers that want a sign-in: the saved one, its renewal, and calls that wait for the person.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::http::{Method, StatusCode};
use axum::response::IntoResponse;
use fl_base::{BoxFuture, Result};
use fl_config::McpHttpServerConfig;
use fl_events::mcp_status::McpServerState::{Failed, Ready};
use fl_mcp::{
    McpElicitationBroker, McpElicitationMode, McpOAuthClient, McpSecureStore, McpSessionOptions,
    McpSessionRuntime, TokenProvider, connect_mcp_servers,
};
use fl_proto::mcp::McpProblemKind;
use serde_json::{Value, json};

use crate::support::{
    Got, Server, call, initialized, json_response, plain_tool, servers, state, status, text_result,
    until,
};

/// Secrets in memory.
#[derive(Clone, Default)]
pub struct Secrets(pub Arc<Mutex<HashMap<String, String>>>);

impl Secrets {
    pub fn read(&self, key: &str) -> Option<Value> {
        let text = self.0.lock().unwrap().get(key).cloned()?;
        Some(serde_json::from_str(&text).unwrap_or(Value::String(text)))
    }

    pub fn write(&self, key: String, value: &Value) {
        let text = value
            .as_str()
            .map_or_else(|| value.to_string(), str::to_owned);
        self.0.lock().unwrap().insert(key, text);
    }
}

impl McpSecureStore for Secrets {
    fn get(&self, key: &str) -> BoxFuture<'static, Result<Option<String>>> {
        let value = self.0.lock().unwrap().get(key).cloned();
        Box::pin(async { Ok(value) })
    }

    fn set(&self, entries: Vec<(String, String)>) -> BoxFuture<'static, Result<()>> {
        self.0.lock().unwrap().extend(entries);
        Box::pin(async { Ok(()) })
    }

    fn delete(&self, key: &str) -> BoxFuture<'static, Result<()>> {
        self.0.lock().unwrap().remove(key);
        Box::pin(async { Ok(()) })
    }

    fn signed_out(&self) -> BoxFuture<'static, Result<()>> {
        Box::pin(async { Ok(()) })
    }
}

pub fn remote(url: &str, more: Value) -> McpHttpServerConfig {
    let mut config = json!({"url": url});
    config
        .as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    match fl_config::parse_mcp_server_config(config).unwrap() {
        fl_config::McpServerConfig::Http(http) => http,
        fl_config::McpServerConfig::Stdio(_) => panic!("not remote"),
    }
}

/// A sign-in without a server to connect afterwards.
pub fn sign_in(config: McpHttpServerConfig, secrets: &Secrets) -> McpOAuthClient {
    McpOAuthClient::new(
        "a",
        config,
        Arc::new(secrets.clone()),
        Arc::new(|| Box::pin(async { Ok(()) })),
    )
}

/// A sign-in service together with an MCP server that wants `Bearer new`. `token` answers the token
/// requests, or leaves them to the service.
pub async fn service(token: impl Fn(&Got) -> Option<Value> + Send + Sync + 'static) -> Server {
    let registrations = AtomicUsize::new(0);
    Server::new(move |got| {
        let base = format!("http://{}", got.header("host")?);
        Some(match got.path.as_str() {
            path if path.contains("oauth-protected-resource") => json_response(
                200,
                &json!({"resource": format!("{base}/mcp"), "authorization_servers": [base]}),
            ),
            path if path.contains("oauth-authorization-server") => json_response(
                200,
                &json!({
                    "issuer": base, "authorization_endpoint": format!("{base}/authorize?theme=dark"),
                    "token_endpoint": format!("{base}/token"),
                    "registration_endpoint": format!("{base}/register"),
                    "code_challenge_methods_supported": ["S256"], "response_types_supported": ["code"]
                }),
            ),
            "/register" => {
                let number = registrations.fetch_add(1, Ordering::Relaxed) + 1;
                let mut client = got.message();
                client["client_id"] = format!("client-{number}").into();
                json_response(201, &client)
            }
            "/token" => match token(got) {
                Some(error) => json_response(400, &error),
                None => json_response(
                    200,
                    &json!({"access_token": "new", "token_type": "Bearer", "expires_in": "3600"}),
                ),
            },
            _ if got.header("authorization") != Some("Bearer new") => status(401),
            _ if got.method() == "tools/list" => got.reply(json!({"tools": [plain_tool("send")]})),
            _ => return None,
        })
    })
    .await
}

async fn connect_signed_in(server: &Server, secrets: &Secrets) -> McpSessionRuntime {
    let secrets = secrets.clone();
    let options = McpSessionOptions {
        token_provider_for: Some(Arc::new(move |_, config| {
            Some(Arc::new(sign_in(config.clone(), &secrets)) as Arc<dyn TokenProvider>)
        })),
        ..Default::default()
    };
    let config = json!({"url": server.url(), "headers": {"cf-id": "gateway-123"}});
    let entries = servers([("remote", config)]);
    connect_mcp_servers(entries, Path::new("."), options).await
}

/// An old sign-in, registered at another port.
pub fn expired(server: &Server) -> Secrets {
    let (secrets, base) = (Secrets::default(), &server.base);
    secrets.write("issuer".into(), &json!(base));
    let tokens = json!({
        "access_token": "old", "refresh_token": "r", "token_type": "Bearer", "expiresAt": 1, "issuer": base
    });
    secrets.write(format!("tokens.{base}"), &tokens);
    let client = json!({
        "client_id": "kept", "issuer": base, "redirect_uris": ["http://127.0.0.1:1/oauth/callback"]
    });
    secrets.write(format!("client.{base}"), &client);
    secrets
}

#[tokio::test]
async fn an_expired_token_is_renewed_in_the_background() {
    let server = service(|_| None).await;
    let secrets = expired(&server);
    let runtime = connect_signed_in(&server, &secrets).await;
    assert_eq!(state(&runtime).state, Ready, "{:?}", state(&runtime));
    let renewals: Vec<_> = server
        .got()
        .into_iter()
        .filter(|got| got.path == "/token")
        .collect();
    assert_eq!(renewals.len(), 1);
    // A gateway in front of the server and its sign-in needs the headers of the settings too.
    assert_eq!(renewals[0].header("cf-id"), Some("gateway-123"));
    let sent = renewals[0].text();
    assert!(
        sent.contains("grant_type=refresh_token&refresh_token=r")
            && sent.contains("client_id=kept")
    );
    assert!(sent.contains("resource=http"), "{sent}");
    assert!(!server.paths().contains(&"/register".to_owned()));
    let saved = secrets.read(&format!("tokens.{}", server.base)).unwrap();
    assert_eq!(
        (&saved["access_token"], &saved["refresh_token"]),
        (&json!("new"), &json!("r"))
    );
    assert!(saved["expiresAt"].as_i64().unwrap() > fl_base::time::now_ms() + 3_000_000);
    runtime.close().await;
}

#[tokio::test]
async fn a_refused_renewal_asks_for_a_sign_in() {
    let server = service(|_| Some(json!({"error": "invalid_grant"}))).await;
    let secrets = expired(&server);
    let runtime = connect_signed_in(&server, &secrets).await;
    let refused = state(&runtime);
    assert_eq!(
        (refused.state, refused.problem.unwrap().kind),
        (Failed, McpProblemKind::SignIn)
    );
    assert_eq!(refused.next_retry_at, None);
    assert!(!server.paths().contains(&"/register".to_owned()));
    runtime.close().await;
}

#[tokio::test]
async fn saying_goodbye_renews_no_token() {
    let server = Server::new(|got| {
        if got.verb == Method::DELETE {
            return Some(status(401));
        }
        let mut answer = got.reply(initialized(
            json!({"tools": {}}),
            json!({"name": "a", "version": "1"}),
        ));
        answer
            .headers_mut()
            .insert("mcp-session-id", "one".parse().unwrap());
        (got.method() == "initialize").then_some(answer)
    })
    .await;
    let secrets = expired(&server);
    let tokens = json!({"access_token": "old", "refresh_token": "r", "token_type": "Bearer"});
    secrets.write(format!("tokens.{}", server.base), &tokens);
    connect_signed_in(&server, &secrets).await.close().await;
    let left = || server.got().iter().any(|got| got.verb == Method::DELETE);
    until("the goodbye", left).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(server.got().last().unwrap().verb, Method::DELETE);
}

#[tokio::test]
async fn a_server_without_a_saved_sign_in_starts_nothing_by_itself() {
    let server = service(|_| None).await;
    let runtime = connect_signed_in(&server, &Secrets::default()).await;
    let refused = state(&runtime);
    assert_eq!(
        (refused.state, refused.problem.unwrap().kind),
        (Failed, McpProblemKind::SignIn)
    );
    assert!(
        server.paths().iter().all(|path| path == "/mcp"),
        "{:?}",
        server.paths()
    );
    runtime.close().await;
}

#[tokio::test]
async fn a_sign_out_wins_over_a_renewal_that_is_under_way() {
    let secrets = Secrets::default();
    let forgotten = secrets.clone();
    let server = service(move |_| {
        forgotten.0.lock().unwrap().clear();
        None
    })
    .await;
    *secrets.0.lock().unwrap() = expired(&server).0.lock().unwrap().clone();
    let client = sign_in(remote(&server.url(), json!({})), &secrets);
    assert_eq!(client.token().await.unwrap(), None);
    assert!(secrets.0.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_token_of_another_service_is_never_sent() {
    let server = service(|_| None).await;
    let secrets = expired(&server);
    // The server now names another service than the one that gave the tokens.
    let tokens = secrets.read(&format!("tokens.{}", server.base)).unwrap();
    secrets.0.lock().unwrap().clear();
    secrets.write("issuer".into(), &json!("https://old.example"));
    secrets.write("tokens.https://old.example".into(), &tokens);
    let client = sign_in(remote(&server.url(), json!({})), &secrets);
    assert_eq!(client.token().await.unwrap(), None);
    assert!(!server.paths().contains(&"/token".to_owned()));
}

struct Fixed(Mutex<&'static str>);

impl TokenProvider for Fixed {
    fn token(&self) -> BoxFuture<'static, Result<Option<String>>> {
        let token = (*self.0.lock().unwrap()).to_owned();
        Box::pin(async { Ok(Some(token)) })
    }

    fn refresh(&self) -> BoxFuture<'static, Result<Option<String>>> {
        Box::pin(async { Ok(None) })
    }

    fn challenge(&self, _challenge: fl_mcp::McpChallenge) {}
}

#[tokio::test]
async fn a_call_waits_for_the_sign_in_and_runs_once_more() {
    let server = Server::new(|got| match got.method().as_str() {
        "tools/list" => Some(got.reply(json!({"tools": [
            {"name": "send", "title": "Send", "inputSchema": {"type": "object"}}
        ]}))),
        "tools/call" if got.header("authorization") != Some("Bearer good") => {
            Some(StatusCode::UNAUTHORIZED.into_response())
        }
        "tools/call" => Some(got.reply(text_result("sent"))),
        _ => None,
    })
    .await;
    let (broker, provider) = (
        McpElicitationBroker::new(),
        Arc::new(Fixed(Mutex::new("bad"))),
    );
    let given = provider.clone();
    let options = McpSessionOptions {
        token_provider_for: Some(Arc::new(move |_, _| {
            Some(given.clone() as Arc<dyn TokenProvider>)
        })),
        elicitation: Some(broker.clone()),
        ..Default::default()
    };
    let entries = servers([("a", json!({"url": server.url()}))]);
    let runtime = connect_mcp_servers(entries, Path::new("."), options).await;
    let calls = || {
        server
            .got()
            .iter()
            .filter(|got| got.method() == "tools/call")
            .count()
    };
    let ask = async || {
        let asking = runtime.clone();
        let asked = tokio::spawn(async move { call(&asking, "mcp_a_send", json!({})).await });
        until("the question", || !broker.pending().is_empty()).await;
        (asked, broker.pending().remove(0))
    };

    let (asked, question) = ask().await;
    assert_eq!(
        (question.mode, question.message.as_str()),
        (McpElicitationMode::SignIn, "Send")
    );
    assert!(
        broker
            .answer(&question.id, json!({"action": "decline"}))
            .unwrap()
    );
    let declined = asked.await.unwrap();
    assert!(
        !declined.ok
            && declined
                .error
                .as_ref()
                .unwrap()
                .contains("did not sign in to a"),
        "{declined:?}"
    );
    assert_eq!(calls(), 1);

    let (asked, question) = ask().await;
    *provider.0.lock().unwrap() = "good";
    runtime.reconnect(Some("a")).await.unwrap();
    assert!(
        broker
            .answer(&question.id, json!({"action": "accept"}))
            .unwrap()
    );
    let sent = asked.await.unwrap();
    assert_eq!((sent.ok, sent.output.as_str()), (true, "sent"), "{sent:?}");
    assert_eq!(calls(), 3);
    runtime.close().await;
}

#[tokio::test]
async fn nobody_is_asked_where_nobody_can_answer() {
    let server = Server::new(|got| match got.method().as_str() {
        "tools/list" => Some(got.reply(json!({"tools": [plain_tool("send")]}))),
        "tools/call" => Some(status(401)),
        _ => None,
    })
    .await;
    let options = McpSessionOptions {
        interactive: false,
        ..Default::default()
    };
    let entries = servers([("a", json!({"url": server.url()}))]);
    let runtime = connect_mcp_servers(entries, Path::new("."), options).await;
    let refused = tokio::time::timeout(
        Duration::from_secs(5),
        call(&runtime, "mcp_a_send", json!({})),
    );
    assert!(!refused.await.unwrap().ok);
    runtime.close().await;
}

#[tokio::test]
async fn a_refusal_says_where_and_for_what_to_sign_in() {
    let service = service(|_| None).await;
    let issuer = service.base.clone();
    let server = Server::new(move |got| {
        let base = format!("http://{}", got.header("host")?);
        Some(match got.path.as_str() {
            "/mcp" => {
                let challenge =
                    format!("Bearer resource_metadata=\"{base}/about\", scope=\"mail\"");
                (StatusCode::UNAUTHORIZED, [("www-authenticate", challenge)]).into_response()
            }
            "/about" => json_response(
                200,
                &json!({"resource": base, "authorization_servers": [issuer]}),
            ),
            _ => status(404),
        })
    })
    .await;
    let client = sign_in(remote(&server.url(), json!({})), &Secrets::default());
    let given = client.clone();
    let options = McpSessionOptions {
        token_provider_for: Some(Arc::new(move |_, _| {
            Some(Arc::new(given.clone()) as Arc<dyn TokenProvider>)
        })),
        ..Default::default()
    };
    let entries = servers([("a", json!({"url": server.url()}))]);
    let runtime = connect_mcp_servers(entries, Path::new("."), options).await;
    assert_eq!(
        state(&runtime).problem.unwrap().kind,
        McpProblemKind::SignIn
    );
    let page = client.start().await.unwrap().url.unwrap();
    assert!(
        page.starts_with(&service.base) && page.contains("scope=mail"),
        "{page}"
    );
    client.cancel();
    runtime.close().await;
}

struct Locked;

impl McpSecureStore for Locked {
    fn get(&self, _: &str) -> BoxFuture<'static, Result<Option<String>>> {
        Box::pin(async { Err(fl_base::Error::internal("keychain locked")) })
    }

    fn set(&self, _: Vec<(String, String)>) -> BoxFuture<'static, Result<()>> {
        Box::pin(async { Ok(()) })
    }

    fn delete(&self, _: &str) -> BoxFuture<'static, Result<()>> {
        Box::pin(async { Ok(()) })
    }

    fn signed_out(&self) -> BoxFuture<'static, Result<()>> {
        Box::pin(async { Ok(()) })
    }
}

#[tokio::test]
async fn a_secret_storage_that_fails_is_named_in_the_state_of_the_server() {
    let server = service(|_| None).await;
    let options = McpSessionOptions {
        token_provider_for: Some(Arc::new(|_, config| {
            let store = Arc::new(Locked);
            let after = Arc::new(|| Box::pin(async { Ok(()) }) as BoxFuture<'static, Result<()>>);
            let client = McpOAuthClient::new("a", config.clone(), store, after);
            Some(Arc::new(client) as Arc<dyn TokenProvider>)
        })),
        ..Default::default()
    };
    let entries = servers([("remote", json!({"url": server.url()}))]);
    let runtime = connect_mcp_servers(entries, Path::new("."), options).await;
    let failed = state(&runtime);
    assert_ne!(failed.state, Ready);
    assert!(
        failed
            .error
            .clone()
            .unwrap_or_default()
            .contains("keychain locked"),
        "{failed:?}"
    );
    runtime.close().await;
}
