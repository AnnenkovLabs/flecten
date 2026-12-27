use std::time::Duration;

use fl_base::error::{Error, codes};
use fl_base::{Abort, Result};
use fl_provider_wire::{
    Bytes, HttpErrors, HttpRequest, HttpResponse, Origin, ProviderFetchOptions, Redirect,
    TransportReason, create_provider_fetch,
};
use futures_util::StreamExt;

use crate::server::{Reply, Server};
use crate::support::{detail, headers};

async fn send(options: ProviderFetchOptions, request: HttpRequest) -> Result<HttpResponse> {
    create_provider_fetch(options)?
        .send(request, &Abort::new())
        .await
}

fn failure(result: Result<HttpResponse>) -> Error {
    result.err().expect("a failure")
}

fn reason(error: &Error) -> TransportReason {
    match detail(error).origin {
        Origin::Transport(reason) => reason,
        origin => panic!("{origin:?} is not of the transport"),
    }
}

#[tokio::test]
async fn a_request_replaces_the_common_headers_and_connections_are_reused() {
    let server = Server::new(|_| Reply::Whole(200, &[("X-Kind", " plain ")], "hello".into())).await;
    let options = ProviderFetchOptions {
        headers: headers(&[("x-api-key", "one"), ("x-common", "yes")]),
        ..Default::default()
    };
    let fetch = create_provider_fetch(options).expect("a fetch");
    for _ in 0..3 {
        let mut request = HttpRequest::post(&server.url, Bytes::from_static(b"{}"));
        request.headers = headers(&[("X-API-Key", "two")]);
        let response = fetch.send(request, &Abort::new()).await.expect("an answer");
        assert!(response.is_ok());
        assert_eq!(response.header("x-kind"), Some("plain"));
        assert_eq!(response.text().await.expect("a body"), "hello");
    }
    let requests = server.requests();
    assert!(
        requests[0].starts_with("POST / HTTP/1.1"),
        "{}",
        requests[0]
    );
    assert!(requests[0].contains("x-api-key: two") && !requests[0].contains("one"));
    assert!(requests[0].contains("x-common: yes") && requests[0].contains("user-agent: flecten/"));
    assert_eq!((requests.len(), server.connections()), (3, 1));
}

#[tokio::test]
async fn a_refusal_has_its_facts_and_no_secrets() {
    let server = Server::new(|request| {
        let key = request
            .lines()
            .find_map(|line| line.strip_prefix("authorization: Bearer "));
        let body = format!("no access for {}", key.unwrap_or_default());
        Reply::Whole(429, &[("retry-after", "7")], body)
    })
    .await;
    let options = |http_errors| ProviderFetchOptions {
        headers: headers(&[("authorization", "Bearer very-private")]),
        http_errors,
        ..Default::default()
    };
    let request = || HttpRequest::get(&server.url);
    let error = failure(send(options(HttpErrors::Fail), request()).await);
    assert_eq!(error.message, "Provider returned HTTP 429.");
    assert_eq!(
        (error.code, error.status()),
        (codes::PROVIDER_FAILED, Some(429))
    );
    assert_eq!(reason(&error), TransportReason::Http);
    assert!(error.retry().allowed);
    assert_eq!(error.retry().after, Some(Duration::from_secs(7)));
    assert_eq!(detail(&error).body, "no access for [redacted]");
    assert!(!format!("{error:?}{:?}", detail(&error)).contains("very-private"));

    let response = send(options(HttpErrors::Answer), request())
        .await
        .expect("an answer");
    assert_eq!((response.status, response.is_ok()), (429, false));
}

#[tokio::test]
async fn silence_ends_with_a_timeout_that_can_be_retried() {
    let server = Server::new(|request| match request.starts_with("GET /body") {
        true => Reply::Stall("half"),
        false => Reply::Silence,
    })
    .await;
    let options = || ProviderFetchOptions {
        timeout: Some(Duration::from_millis(80)),
        idle_timeout: Some(Duration::from_millis(60)),
        ..Default::default()
    };
    let error = failure(send(options(), HttpRequest::get(&server.url)).await);
    assert_eq!(error.message, "Provider timed out after 80 ms.");
    assert_eq!(
        (reason(&error), error.retry().allowed),
        (TransportReason::Timeout, true)
    );

    let request = HttpRequest::get(&format!("{}/body", server.url));
    let mut body = send(options(), request).await.expect("headers").body;
    assert_eq!(body.next().await.expect("a piece").expect("bytes"), "half");
    let error = body.next().await.expect("an end").expect_err("a stall");
    assert_eq!(error.message, "Provider stream stalled for 60 ms.");
    assert_eq!(
        (reason(&error), error.retry().allowed),
        (TransportReason::Timeout, true)
    );
    assert!(body.next().await.is_none());
}

#[tokio::test]
async fn a_stopped_request_ends_with_the_reason_of_its_signal() {
    let server = Server::new(|request| match request.starts_with("GET /body") {
        true => Reply::Stall("half"),
        false => Reply::Silence,
    })
    .await;
    let fetch = create_provider_fetch(ProviderFetchOptions::default()).expect("a fetch");
    let signal = Abort::new();
    let stop = Error::new(codes::TIMEOUT, "too slow");
    let (result, ()) = tokio::join!(fetch.send(HttpRequest::get(&server.url), &signal), async {
        tokio::time::sleep(Duration::from_millis(30)).await;
        signal.abort(stop.clone());
    });
    assert_eq!(failure(result).message, "too slow");

    let signal = Abort::new();
    let request = HttpRequest::get(&format!("{}/body", server.url));
    let response = fetch.send(request, &signal).await.expect("headers");
    signal.abort(stop);
    assert_eq!(
        response.text().await.expect_err("a stop").message,
        "too slow"
    );
}

#[tokio::test]
async fn a_lost_connection_is_a_network_failure() {
    let server = Server::new(|_| Reply::Break("half")).await;
    let request = HttpRequest::get(&server.url);
    let response = send(ProviderFetchOptions::default(), request)
        .await
        .expect("headers");
    let error = response.text().await.expect_err("a broken body");
    assert!(
        error
            .message
            .starts_with("The provider broke off its answer: "),
        "{error}"
    );
    assert_eq!(
        (reason(&error), error.retry().allowed),
        (TransportReason::Network, true)
    );

    let url = free_address().await;
    let error = failure(send(ProviderFetchOptions::default(), HttpRequest::get(&url)).await);
    assert!(
        error.message.starts_with("Could not reach provider: "),
        "{error}"
    );
    assert_eq!(
        (reason(&error), error.retry().allowed),
        (TransportReason::Network, true)
    );
}

/// An address where nobody listens.
async fn free_address() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a port");
    format!("http://{}", listener.local_addr().expect("an address"))
}

fn through(proxy: &str) -> ProviderFetchOptions {
    ProviderFetchOptions {
        proxy: Some(proxy.to_owned()),
        ..Default::default()
    }
}

#[tokio::test]
async fn a_proxy_gets_the_request_or_the_blame() {
    let proxy = Server::new(|_| Reply::Whole(200, &[], "from the proxy".into())).await;
    let request = || HttpRequest::get("http://provider.example/v1/models");
    let response = send(through(&format!(" {} ", proxy.url)), request())
        .await
        .expect("an answer");
    assert_eq!(response.text().await.expect("a body"), "from the proxy");
    assert!(proxy.requests()[0].starts_with("GET http://provider.example/v1/models "));

    let error = failure(send(through(&free_address().await), request()).await);
    assert!(
        error.message.starts_with("Proxy connection failed: "),
        "{error}"
    );
    assert_eq!(
        (reason(&error), error.retry().allowed),
        (TransportReason::Proxy, false)
    );
    assert_eq!(error.code, codes::PROVIDER_FAILED);

    // The proxy works here, so the lost answer is worth another try.
    let broken = Server::new(|_| Reply::Break("half")).await;
    let response = send(through(&broken.url), request())
        .await
        .expect("headers");
    let error = response.text().await.expect_err("a broken body");
    assert_eq!(
        (reason(&error), error.retry().allowed),
        (TransportReason::Network, true)
    );
}

#[test]
fn a_proxy_that_cannot_work_is_refused_at_once() {
    let refusal = |proxy| {
        create_provider_fetch(through(proxy))
            .err()
            .expect("a refusal")
    };
    let error = refusal("socks5://127.0.0.1:1080");
    assert_eq!(
        error.message,
        "Unsupported proxy scheme \"socks5\". Only http:// and https:// proxies are supported."
    );
    assert_eq!(
        (error.code, reason(&error)),
        (codes::INVALID_INPUT, TransportReason::Proxy)
    );
    let error = refusal("not a proxy");
    assert_eq!(
        error.message,
        "Invalid proxy URL. Expected http://host:port."
    );
}

#[tokio::test]
async fn redirects_are_followed_shown_or_refused() {
    let server = Server::new(|request| match request.starts_with("GET /moved") {
        true => Reply::Whole(200, &[], "arrived".into()),
        false => Reply::Whole(302, &[("location", "/moved")], String::new()),
    })
    .await;
    let get = |redirect| {
        let request = HttpRequest {
            redirect,
            ..HttpRequest::get(&server.url)
        };
        send(ProviderFetchOptions::default(), request)
    };
    assert_eq!(
        get(Redirect::Follow)
            .await
            .expect("an answer")
            .text()
            .await
            .expect("text"),
        "arrived"
    );
    assert_eq!(get(Redirect::Manual).await.expect("an answer").status, 302);
    let error = failure(get(Redirect::Refuse).await);
    assert_eq!(
        error.message,
        "Could not reach provider: unexpected redirect"
    );
    assert!(!error.retry().allowed);
    assert_eq!(server.requests().len(), 4);

    let near = get(Redirect::SameHost).await.expect("an answer");
    assert_eq!(near.text().await.expect("text"), "arrived");
    let away =
        Server::new(|_| Reply::Whole(307, &[("location", "http://localhost:1/")], String::new()))
            .await;
    let request = HttpRequest {
        redirect: Redirect::SameHost,
        ..HttpRequest::get(&away.url)
    };
    let error = failure(send(ProviderFetchOptions::default(), request).await);
    assert!(
        error.message.ends_with("redirected to another host"),
        "{error}"
    );
    assert_eq!(away.requests().len(), 1);
}
