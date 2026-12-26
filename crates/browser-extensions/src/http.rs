//! Downloads: whole files from the stores, parts of the browser archives.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use fl_base::{Abort, BoxFuture, Error, Result, abortable, codes};
use futures_util::StreamExt;
use reqwest::header::{CONTENT_RANGE, RANGE};

const MAX_BYTES: usize = 100 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(120);
/// A download that sends nothing for this long has stalled.
const IDLE: Duration = Duration::from_secs(60);

static CLIENT: LazyLock<Option<reqwest::Client>> = LazyLock::new(|| {
    // Ignored when a provider is already installed.
    // The workspace builds TLS with ring only, which rustls marks as old.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder().build().ok()
});

fn client() -> Result<reqwest::Client> {
    CLIENT
        .clone()
        .ok_or_else(|| Error::internal("no HTTP client"))
}

fn failed(error: reqwest::Error) -> Error {
    // The address may carry a signature, so it is left out.
    Error::new(
        codes::IO,
        format!("Download failed: {}", error.without_url()),
    )
}

/// Gets the whole body of an address. The stores are reached only through this.
pub trait Fetch: Send + Sync {
    fn get(&self, url: String, signal: Abort) -> BoxFuture<'static, Result<Vec<u8>>>;
}

/// Redirects are followed; 100 MB and two minutes are the most.
pub struct HttpFetch;

impl Fetch for HttpFetch {
    fn get(&self, url: String, signal: Abort) -> BoxFuture<'static, Result<Vec<u8>>> {
        let limit = signal.with_timeout(TIMEOUT);
        let work: BoxFuture<'static, Result<Vec<u8>>> = Box::pin(async move {
            let response = client()?.get(&url).send().await.map_err(failed)?;
            let status = response.status();
            if !status.is_success() {
                let message = format!("The store answered HTTP {}.", status.as_u16());
                return Err(Error::new(codes::IO, message).with_status(status.as_u16()));
            }
            let mut body = response.bytes_stream();
            let mut all = Vec::new();
            while let Some(chunk) = body.next().await {
                let chunk = chunk.map_err(failed)?;
                if all.len() + chunk.len() > MAX_BYTES {
                    return Err(Error::new(
                        codes::TOO_LARGE,
                        "The extension is larger than 100 MB.",
                    ));
                }
                all.extend_from_slice(&chunk);
            }
            Ok(all)
        });
        Box::pin(async move { abortable(work, &limit).await })
    }
}

pub(crate) type OnBytes = Arc<dyn Fn(u64) + Send + Sync>;

pub(crate) struct Part {
    pub bytes: Vec<u8>,
    /// The size of the whole file.
    pub total: u64,
}

async fn idle<T>(work: impl Future<Output = T>) -> Result<T> {
    tokio::time::timeout(IDLE, work)
        .await
        .map_err(|_| Error::new(codes::TIMEOUT, "The download stalled."))
}

/// At most `length` bytes from `from`; a server that sends more is cut off.
pub(crate) fn fetch_range(
    url: &str,
    from: u64,
    length: u64,
    signal: &Abort,
    on_bytes: Option<OnBytes>,
) -> BoxFuture<'static, Result<Part>> {
    let url = url.to_owned();
    let signal = signal.clone();
    let work: BoxFuture<'static, Result<Part>> = Box::pin(async move {
        let range = format!("bytes={from}-{}", from + length.saturating_sub(1));
        let response = idle(client()?.get(&url).header(RANGE, range).send())
            .await?
            .map_err(failed)?;
        if response.status() != reqwest::StatusCode::PARTIAL_CONTENT {
            let status = response.status().as_u16();
            let message = format!("Download failed: HTTP {status} for a part of {url}");
            return Err(Error::new(codes::IO, message).with_status(status));
        }
        let total = response
            .headers()
            .get(CONTENT_RANGE)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.rsplit('/').next()?.parse().ok())
            .ok_or_else(|| Error::new(codes::IO, "The server named no size."))?;
        let mut body = response.bytes_stream();
        let mut bytes = Vec::new();
        while let Some(chunk) = idle(body.next()).await? {
            let chunk = chunk.map_err(failed)?;
            if (bytes.len() + chunk.len()) as u64 > length {
                return Err(Error::new(
                    codes::TOO_LARGE,
                    "The server sent more than asked.",
                ));
            }
            bytes.extend_from_slice(&chunk);
            if let Some(count) = &on_bytes {
                count(chunk.len() as u64);
            }
        }
        Ok(Part { bytes, total })
    });
    Box::pin(async move { abortable(work, &signal).await })
}
