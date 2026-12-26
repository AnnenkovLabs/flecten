use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::{ConnectInfo, Request};
use axum::response::Response;
use fl_base::task::{self, TaskScope};
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_ports::OnDrop;
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::sleep;

use crate::problem::problem_of;

/// A connection without a request for this long is closed.
const IDLE: Duration = Duration::from_secs(30);
/// The pause after a connection could not be accepted, for example without free file descriptors.
const ACCEPT_PAUSE: Duration = Duration::from_millis(100);
const STOP_GRACE: Duration = Duration::from_secs(1);

/// Answers one request.
pub type FetchHandler = Arc<dyn Fn(Request) -> BoxFuture<'static, Response> + Send + Sync>;

/// In a request: stops with the listener, for the connections that outlive the request.
#[derive(Clone)]
pub(crate) struct Closing(pub Abort);

/// In a request: stops when its client goes away before the answer.
#[derive(Clone)]
pub(crate) struct ClientGone(pub Abort);

/// A listener with its connections; dropping it cuts them.
pub struct Server {
    address: SocketAddr,
    scope: Arc<TaskScope>,
}

/// Serves HTTP/1.1 on a listener. The address of the peer is in the request as
/// `ConnectInfo<SocketAddr>`. A handler runs to its end also when its client goes away, see
/// `client_gone`.
pub fn serve(listener: TcpListener, handler: FetchHandler) -> Result<Server> {
    let address = listener.local_addr()?;
    let scope = Arc::new(TaskScope::new(&Abort::new()));
    let connections = Arc::downgrade(&scope);
    let stop = scope.abort().clone();
    let accept = async move {
        loop {
            let accepted = tokio::select! {
                accepted = listener.accept() => accepted,
                _ = stop.cancelled() => return,
            };
            let Ok((stream, peer)) = accepted else {
                sleep(ACCEPT_PAUSE).await;
                continue;
            };
            let Some(scope) = connections.upgrade() else {
                return;
            };
            let connection = connection(stream, peer, Arc::clone(&handler), stop.clone());
            scope.spawn("http connection", Box::pin(connection));
        }
    };
    scope.spawn("http listener", Box::pin(accept));
    Ok(Server { address, scope })
}

impl Server {
    /// Where it listens.
    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// Frees the port and cuts every connection, also those with an answer on its way.
    pub fn stop(&self) -> BoxFuture<'static, ()> {
        self.scope.dispose(STOP_GRACE)
    }
}

async fn connection(stream: TcpStream, peer: SocketAddr, handler: FetchHandler, stop: Abort) {
    let _ = stream.set_nodelay(true);
    let closing = stop.clone();
    let service = service_fn(move |request| {
        let answer = answer(request, peer, &handler, &closing);
        async move { Ok::<_, Infallible>(answer.await) }
    });
    let connection = http1::Builder::new()
        .timer(TokioTimer::new())
        .header_read_timeout(IDLE)
        .serve_connection(TokioIo::new(stream), service)
        .with_upgrades();
    tokio::select! {
        _ = connection => {}
        _ = stop.cancelled() => {}
    }
}

fn answer(
    request: hyper::Request<Incoming>,
    peer: SocketAddr,
    handler: &FetchHandler,
    stop: &Abort,
) -> BoxFuture<'static, Response> {
    let gone = Abort::new();
    let mut request = request.map(Body::new);
    request.extensions_mut().insert(ConnectInfo(peer));
    request.extensions_mut().insert(Closing(stop.clone()));
    request.extensions_mut().insert(ClientGone(gone.clone()));
    let work = handler(request);
    let answered = task::detached("request", Box::pin(async move { Ok(work.await) }));
    Box::pin(async move {
        let left = OnDrop::new(Box::new(move || gone.cancel()));
        let response = answered
            .await
            .unwrap_or_else(|error: Error| problem_of(&error));
        left.forget();
        response
    })
}
