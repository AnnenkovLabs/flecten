//! The local page that the browser returns to after a sign-in.

use std::collections::HashMap;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::Query;
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};
use axum::routing::get;
use axum::serve::Listener;
use axum::{Router, serve};
use fl_base::{BoxFuture, Result, task};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

/// One address for every sign-in: services without app registration ask the person to enter it.
const PORT: u16 = 47823;
/// The address to allow in the settings of a service.
pub const MCP_REDIRECT: &str = "http://127.0.0.1:47823/oauth/callback";

/// What to show in the browser.
pub(super) enum Page {
    SignedIn,
    Failed,
    /// The request belongs to no sign-in that runs now.
    Unknown,
}

/// Gets the parameters of a return from the browser.
pub(super) type OnReturn =
    Arc<dyn Fn(HashMap<String, String>) -> BoxFuture<'static, Page> + Send + Sync>;

fn page(status: StatusCode, title: &str, text: &str) -> Response {
    let html = format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>{title}</title><style>:root{{color-scheme:light dark}}body{{font-family:system-ui,sans-serif;text-align:center;margin:20vh 1rem}}</style></head><body><h1>{title}</h1><p>{text}</p></body></html>"
    );
    (status, Html(html)).into_response()
}

impl IntoResponse for Page {
    fn into_response(self) -> Response {
        match self {
            Self::SignedIn => page(
                StatusCode::OK,
                "Signed in",
                "You can close this tab and return to Flecten.",
            ),
            Self::Failed => page(
                StatusCode::BAD_REQUEST,
                "Sign-in did not finish",
                "Return to Flecten and try again.",
            ),
            Self::Unknown => (StatusCode::BAD_REQUEST, "Invalid OAuth state").into_response(),
        }
    }
}

/// The open port. `_open` tells that it is free again, so it is dropped after the listener.
struct Port {
    listener: TcpListener,
    _open: oneshot::Sender<()>,
}

impl Listener for Port {
    type Io = TcpStream;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (TcpStream, SocketAddr) {
        Listener::accept(&mut self.listener).await
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.listener.local_addr()
    }
}

/// Listens until `stop` and gives the address to return to, with a receiver that ends when the
/// port is free again. An answer that is being written then still reaches the browser.
pub(super) async fn listen(
    on_return: OnReturn,
    stop: CancellationToken,
) -> Result<(String, oneshot::Receiver<()>)> {
    let listener = match TcpListener::bind(("127.0.0.1", PORT)).await {
        Ok(listener) => listener,
        // Taken by another sign-in or program.
        Err(_) => TcpListener::bind(("127.0.0.1", 0)).await?,
    };
    let port = listener.local_addr()?.port();
    let (open, free) = oneshot::channel();
    let port_of_page = Port {
        listener,
        _open: open,
    };
    let answer = move |Query(parameters): Query<HashMap<String, String>>| on_return(parameters);
    let app = Router::new().route("/oauth/callback", get(answer));
    task::spawn(
        "mcp-sign-in-page",
        Box::pin(async move {
            // Without the page the sign-in runs into its time limit, which says so.
            let _ = serve(port_of_page, app)
                .with_graceful_shutdown(stop.cancelled_owned())
                .await;
        }),
    );
    Ok((format!("http://127.0.0.1:{port}/oauth/callback"), free))
}
