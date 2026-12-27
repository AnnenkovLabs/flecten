//! Opens a WebSocket to another machine. The plain connector goes straight there; this one takes
//! the proxy that the environment names, as the HTTP requests beside it do.

use std::io;

use fl_base::{BoxFuture, Error, Result};
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::client::legacy::connect::proxy::Tunnel;
use hyper_util::client::proxy::matcher::Matcher;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::handshake::client::{Request, Response};
use tokio_tungstenite::tungstenite::http::Uri;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, client_async_tls_with_config, connect_async_with_config,
};
use tower_service::Service;

type Dialed = (WebSocketStream<MaybeTlsStream<TcpStream>>, Response);

/// Proxy rules know `http` and `https`: a socket takes the proxy of the scheme it upgrades from.
fn upgraded_from(uri: &Uri) -> Option<Uri> {
    let scheme = if uri.scheme_str() == Some("wss") {
        "https"
    } else {
        "http"
    };
    let mut parts = uri.clone().into_parts();
    parts.scheme = scheme.parse().ok();
    Uri::from_parts(parts).ok()
}

pub fn dial(
    request: Request,
    config: Option<WebSocketConfig>,
) -> BoxFuture<'static, Result<Dialed>> {
    through(Matcher::from_env(), request, config)
}

fn through(
    proxies: Matcher,
    request: Request,
    config: Option<WebSocketConfig>,
) -> BoxFuture<'static, Result<Dialed>> {
    Box::pin(async move {
        let failed = |error: &dyn std::fmt::Display| Error::internal(error.to_string());
        let target =
            upgraded_from(request.uri()).ok_or_else(|| Error::internal("no address to dial"))?;
        let Some(proxy) = proxies.intercept(&target) else {
            return connect_async_with_config(request, config, true)
                .await
                .map_err(|error| failed(&error));
        };
        if proxy.uri().scheme_str() != Some("http") {
            return Err(Error::internal("only an http:// proxy carries a socket"));
        }
        let mut tunnel = Tunnel::new(proxy.uri().clone(), HttpConnector::new());
        if let Some(auth) = proxy.basic_auth() {
            tunnel = tunnel.with_auth(auth.clone());
        }
        std::future::poll_fn(|context| tunnel.poll_ready(context))
            .await
            .map_err(|error| failed(&error))?;
        let stream = tunnel
            .call(target)
            .await
            .map_err(|error| failed(&error))?
            .into_inner();
        stream
            .set_nodelay(true)
            .map_err(|error: io::Error| failed(&error))?;
        client_async_tls_with_config(request, stream, config, None)
            .await
            .map_err(|error| failed(&error))
    })
}

#[cfg(test)]
mod tests {
    use futures_util::{SinkExt, StreamExt};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;

    use super::*;

    #[tokio::test]
    async fn a_socket_goes_through_the_proxy_that_is_named() {
        let proxy = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", proxy.local_addr().unwrap());
        // Answers CONNECT and then is the other side itself.
        let asked = tokio::spawn(async move {
            let (mut stream, _) = proxy.accept().await.unwrap();
            let mut head = Vec::new();
            while !head.ends_with(b"\r\n\r\n") {
                head.push(stream.read_u8().await.unwrap());
            }
            stream.write_all(b"HTTP/1.1 200 OK\r\n\r\n").await.unwrap();
            let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
            let heard = socket.next().await.unwrap().unwrap();
            socket.send(heard).await.unwrap();
            String::from_utf8(head).unwrap()
        });
        let proxies = Matcher::builder().http(address).build();
        // A name that resolves nowhere: only the proxy can reach it.
        let request = "ws://computer.invalid:4318/api/link"
            .into_client_request()
            .unwrap();
        let (mut socket, _) = through(proxies, request, None).await.unwrap();
        socket.send("hello".into()).await.unwrap();
        let echoed = socket.next().await.unwrap().unwrap();
        assert_eq!(echoed.to_text().unwrap(), "hello");
        assert!(
            asked
                .await
                .unwrap()
                .starts_with("CONNECT computer.invalid:4318 HTTP/1.1")
        );
    }
}
