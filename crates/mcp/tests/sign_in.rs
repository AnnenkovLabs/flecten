//! A sign-in that the person starts.

use std::sync::Arc;
use std::time::Duration;

use fl_base::{BoxFuture, Result};
use fl_mcp::{MCP_REDIRECT, McpAuthorizationState, McpOAuthClient, McpSecureStore, TokenProvider};
use fl_proto::mcp::McpProblemKind;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use url::Url;

use crate::protected::{Secrets, expired, remote, service, sign_in};
use crate::support::{Server, json_response, status};

/// What a browser gets from `address`.
async fn open(address: &Url) -> std::io::Result<String> {
    let mut stream = TcpStream::connect(("127.0.0.1", address.port().unwrap())).await?;
    let path = format!("{}?{}", address.path(), address.query().unwrap_or_default());
    let request = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await?;
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await?;
    Ok(answer)
}

fn parameter(url: &Url, name: &str) -> Option<String> {
    url.query_pairs()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned())
}

/// Starts a sign-in and gives the page of the service.
async fn page(client: &McpOAuthClient) -> Url {
    let pending = client.start().await.unwrap();
    assert_eq!(pending.state, McpAuthorizationState::Pending);
    assert_eq!(client.status(), Some(pending.clone()));
    Url::parse(&pending.url.unwrap()).unwrap()
}

/// The address that the service sends the browser back to.
fn back(page: &Url, parameters: &[(&str, &str)]) -> Url {
    let mut url = Url::parse(&parameter(page, "redirect_uri").unwrap()).unwrap();
    url.query_pairs_mut()
        .append_pair("state", &parameter(page, "state").unwrap())
        .extend_pairs(parameters);
    url
}

fn registrations(server: &Server) -> usize {
    server
        .paths()
        .iter()
        .filter(|path| *path == "/register")
        .count()
}

#[tokio::test]
async fn a_code_becomes_a_saved_sign_in() {
    let server = service(|_| None).await;
    let secrets = Secrets::default();
    let config =
        json!({"oauth": {"scopes": ["read", "write"]}, "headers": {"X-Gateway": "gateway-id"}});
    let client = sign_in(remote(&server.url(), config), &secrets);
    let page = page(&client).await;
    assert_eq!(page.path(), "/authorize");
    for (name, value) in [
        ("theme", "dark"),
        ("response_type", "code"),
        ("client_id", "client-1"),
        ("code_challenge_method", "S256"),
        ("scope", "read write"),
        ("resource", &server.url()),
    ] {
        assert_eq!(parameter(&page, name).as_deref(), Some(value), "{name}");
    }

    // Another page cannot end the sign-in.
    let mut forged = back(&page, &[("code", "evil")]);
    forged.set_query(Some("state=guess&code=evil"));
    assert!(open(&forged).await.unwrap().starts_with("HTTP/1.1 400"));
    forged.set_query(Some("code=evil"));
    assert!(open(&forged).await.unwrap().contains("Invalid OAuth state"));
    assert_eq!(
        client.status().unwrap().state,
        McpAuthorizationState::Pending
    );

    let answer = open(&back(&page, &[("code", "c")])).await.unwrap();
    assert!(
        answer.starts_with("HTTP/1.1 200") && answer.contains("<h1>Signed in</h1>"),
        "{answer}"
    );
    assert_eq!(
        client.status().unwrap().state,
        McpAuthorizationState::Authorized
    );
    assert!(client.sign_in().signed_in);
    let saved = secrets.read(&format!("tokens.{}", server.base)).unwrap();
    assert_eq!(
        (&saved["access_token"], &saved["issuer"]),
        (&json!("new"), &json!(server.base))
    );
    assert_eq!(secrets.read("issuer").unwrap(), json!(server.base));
    let sent = server
        .got()
        .into_iter()
        .find(|got| got.path == "/token")
        .unwrap();
    let sent = sent.text();
    assert!(
        sent.contains("grant_type=authorization_code&code=c&code_verifier="),
        "{sent}"
    );
    let gateway = |path: &str| {
        let got = server
            .got()
            .into_iter()
            .find(|got| got.path.contains(path))
            .unwrap();
        got.header("x-gateway").map(str::to_owned)
    };
    assert_eq!(
        gateway("oauth-protected-resource").as_deref(),
        Some("gateway-id")
    );

    // The state works only once.
    let again = open(&back(&page, &[("code", "c")])).await;
    assert!(again.is_err() || !again.unwrap().starts_with("HTTP/1.1 200"));
    client.forget().await.unwrap();
    assert!(secrets.0.lock().unwrap().is_empty());
    assert_eq!((client.status(), client.sign_in().signed_in), (None, false));
}

#[tokio::test]
async fn a_new_address_to_return_to_is_registered_again() {
    let server = service(|_| None).await;
    let client = sign_in(remote(&server.url(), json!({})), &Secrets::default());
    let mut last = String::new();
    let mut expected = 0;
    for _ in 0..3 {
        let redirect = parameter(&page(&client).await, "redirect_uri").unwrap();
        expected += usize::from(redirect != last);
        assert_eq!(registrations(&server), expected);
        last = redirect;
        client.cancel();
        assert_eq!(client.status(), None);
    }
    // Something else listens at the usual address.
    let mut blocker = None;
    for _ in 0..200 {
        blocker = TcpListener::bind(("127.0.0.1", 47823)).await.ok();
        if blocker.is_some() {
            break;
        }
        // Another test signs in at the moment.
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let redirect = parameter(&page(&client).await, "redirect_uri").unwrap();
    assert_ne!(redirect, MCP_REDIRECT);
    client.cancel();
    drop(blocker);
}

#[tokio::test]
async fn an_entered_client_id_needs_no_registration() {
    let server = service(|_| None).await;
    let oauth = json!({"oauth": {"clientId": "app", "clientSecret": "app-secret"}});
    let client = sign_in(remote(&server.url(), oauth), &Secrets::default());
    let page = page(&client).await;
    assert_eq!(parameter(&page, "client_id").as_deref(), Some("app"));
    assert!(
        open(&back(&page, &[("code", "c")]))
            .await
            .unwrap()
            .starts_with("HTTP/1.1 200")
    );
    assert_eq!(registrations(&server), 0);
    let sent = server
        .got()
        .into_iter()
        .find(|got| got.path == "/token")
        .unwrap();
    // base64 of `app:app-secret`
    assert_eq!(
        sent.header("authorization"),
        Some("Basic YXBwOmFwcC1zZWNyZXQ=")
    );
}

#[tokio::test]
async fn a_declined_sign_in_says_why_and_ends_the_page() {
    let server = service(|_| None).await;
    let client = sign_in(remote(&server.url(), json!({})), &Secrets::default());
    let page = page(&client).await;
    let answer = open(&back(&page, &[("error", "access_denied")]))
        .await
        .unwrap();
    assert!(answer.starts_with("HTTP/1.1 400") && answer.contains("Sign-in did not finish"));
    let failed = client.status().unwrap();
    assert_eq!(
        (failed.state, failed.error.as_deref()),
        (McpAuthorizationState::Error, Some("access_denied"))
    );
    assert!(!client.sign_in().signed_in);
}

#[tokio::test]
async fn a_service_that_forgot_the_registration_gets_a_new_one() {
    let server = service(|got| {
        got.text()
            .contains("client_id=client-1")
            .then(|| json!({"error": "invalid_client"}))
    })
    .await;
    let secrets = Secrets::default();
    let client = sign_in(remote(&server.url(), json!({})), &secrets);
    let first = page(&client).await;
    assert!(
        open(&back(&first, &[("code", "c")]))
            .await
            .unwrap()
            .starts_with("HTTP/1.1 400")
    );
    assert_eq!(
        client.status().unwrap().error.as_deref(),
        Some("invalid_client")
    );
    let second = page(&client).await;
    assert_eq!(parameter(&second, "client_id").as_deref(), Some("client-2"));
    assert!(
        open(&back(&second, &[("code", "c")]))
            .await
            .unwrap()
            .starts_with("HTTP/1.1 200")
    );
}

#[tokio::test]
async fn an_answer_that_names_another_service_is_refused() {
    let server = service(|_| None).await;
    let client = sign_in(remote(&server.url(), json!({})), &Secrets::default());
    let page = page(&client).await;
    let answer = open(&back(
        &page,
        &[("code", "c"), ("iss", "https://evil.example")],
    ))
    .await
    .unwrap();
    assert!(answer.starts_with("HTTP/1.1 400"));
    assert!(
        client
            .status()
            .unwrap()
            .error
            .unwrap()
            .contains("Issuer mismatch")
    );
    assert!(!server.paths().contains(&"/token".to_owned()));
}

#[tokio::test]
async fn a_service_without_registration_asks_for_a_client_id() {
    let server = Server::new(|got| {
        let base = format!("http://{}", got.header("host")?);
        Some(match got.path.as_str() {
            "/.well-known/oauth-authorization-server" => json_response(
                200,
                &json!({
                    "issuer": base, "authorization_endpoint": format!("{base}/authorize"),
                    "token_endpoint": format!("{base}/token"), "response_types_supported": ["code"]
                }),
            ),
            _ => status(404),
        })
    })
    .await;
    let client = sign_in(remote(&server.url(), json!({})), &Secrets::default());
    let error = client.start().await.unwrap_err();
    assert!(
        error.message.contains("dynamic client registration"),
        "{}",
        error.message
    );
    assert_eq!(
        client.sign_in().problem.unwrap().kind,
        McpProblemKind::ClientId
    );
    assert_eq!(client.status(), None);

    let gone = sign_in(
        remote("http://127.0.0.1:9/mcp", json!({})),
        &Secrets::default(),
    );
    assert!(gone.start().await.is_err());
    assert_eq!(
        gone.sign_in().problem.unwrap().kind,
        McpProblemKind::Unreachable
    );
}

#[tokio::test]
async fn metadata_of_another_issuer_is_refused() {
    let server = Server::new(|got| {
        let metadata = json!({
            "issuer": "https://evil.example", "authorization_endpoint": "https://evil.example/authorize",
            "token_endpoint": "https://evil.example/token", "response_types_supported": ["code"]
        });
        Some(if got.path.contains("authorization-server") { json_response(200, &metadata) } else { status(404) })
    })
    .await;
    let client = sign_in(remote(&server.url(), json!({})), &Secrets::default());
    assert!(
        client
            .start()
            .await
            .unwrap_err()
            .message
            .contains("Issuer mismatch")
    );
}

/// Secrets that another process renews while this one waits for its turn.
struct Neighbour(Secrets, String);

impl McpSecureStore for Neighbour {
    fn get(&self, key: &str) -> BoxFuture<'static, Result<Option<String>>> {
        self.0.get(key)
    }

    fn set(&self, entries: Vec<(String, String)>) -> BoxFuture<'static, Result<()>> {
        self.0.set(entries)
    }

    fn delete(&self, key: &str) -> BoxFuture<'static, Result<()>> {
        self.0.delete(key)
    }

    fn signed_out(&self) -> BoxFuture<'static, Result<()>> {
        self.0.signed_out()
    }

    fn renewal_lock(&self) -> BoxFuture<'static, Result<Box<dyn Send>>> {
        let tokens =
            json!({"access_token": "theirs", "refresh_token": "s", "token_type": "Bearer"});
        self.0.write(self.1.clone(), &tokens);
        Box::pin(async { Ok(Box::new(()) as Box<dyn Send>) })
    }
}

#[tokio::test]
async fn a_token_renewed_by_another_process_is_not_renewed_again() {
    let server = service(|_| Some(json!({"error": "invalid_grant"}))).await;
    let store = Neighbour(expired(&server), format!("tokens.{}", server.base));
    let client = McpOAuthClient::new(
        "a",
        remote(&server.url(), json!({})),
        Arc::new(store),
        Arc::new(|| Box::pin(async { Ok(()) })),
    );
    assert_eq!(client.refresh().await.unwrap().as_deref(), Some("theirs"));
    assert!(!server.paths().contains(&"/token".to_owned()));
}
