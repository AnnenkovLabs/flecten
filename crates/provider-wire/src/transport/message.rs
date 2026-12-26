//! A request and its answer.

use std::time::Duration;

use bytes::Bytes;
use fl_base::strings::lossy;
use fl_base::{BoxFuture, Result};
use futures_util::StreamExt;
use futures_util::stream::BoxStream;
use reqwest::Method;
use reqwest::header::HeaderMap;
use tokio::time::{Instant, timeout_at};

use super::Redirect;
use crate::limit_windows::header;

/// A body as it arrives. Dropping it ends the request.
pub type ByteStream = BoxStream<'static, Result<Bytes>>;

/// More than this of a refusal says nothing new.
const MAX_ERROR_BODY: usize = 1 << 20;
/// The status is known already, so its explanation is not waited for much longer.
const ERROR_BODY_TIME: Duration = Duration::from_secs(10);

#[derive(Clone)]
pub struct HttpRequest {
    pub method: Method,
    pub url: String,
    pub headers: HeaderMap,
    pub body: Option<Bytes>,
    pub redirect: Redirect,
}

impl HttpRequest {
    pub fn get(url: &str) -> Self {
        Self {
            method: Method::GET,
            url: url.to_owned(),
            headers: HeaderMap::new(),
            body: None,
            redirect: Redirect::default(),
        }
    }

    pub fn post(url: &str, body: Bytes) -> Self {
        Self {
            method: Method::POST,
            body: Some(body),
            ..Self::get(url)
        }
    }
}

/// Status and headers of an answer with the body still to come.
pub struct HttpResponse {
    pub status: u16,
    pub headers: HeaderMap,
    pub body: ByteStream,
}

impl HttpResponse {
    pub fn is_ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// The trimmed text of a header.
    pub fn header(&self, name: &str) -> Option<&str> {
        header(&self.headers, name)
    }

    /// The whole body as text.
    pub fn text(self) -> BoxFuture<'static, Result<String>> {
        let mut body = self.body;
        Box::pin(async move {
            let mut bytes = Vec::new();
            while let Some(piece) = body.next().await {
                bytes.extend_from_slice(&piece?);
            }
            let text = lossy(bytes);
            Ok(text
                .strip_prefix('\u{feff}')
                .map_or_else(|| text.clone(), str::to_owned))
        })
    }
}

/// The body of a refusal as far as it can be read.
pub(crate) async fn error_text(mut body: ByteStream) -> String {
    let deadline = Instant::now() + ERROR_BODY_TIME;
    let mut bytes = Vec::new();
    while bytes.len() < MAX_ERROR_BODY
        && let Ok(Some(Ok(piece))) = timeout_at(deadline, body.next()).await
    {
        bytes.extend_from_slice(&piece);
    }
    lossy(bytes)
}
