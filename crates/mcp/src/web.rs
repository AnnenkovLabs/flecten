//! HTTP as every part of the crate uses it.

use fl_base::{Error, Result, codes};
use futures_util::StreamExt;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, LOCATION};
use reqwest::{ClientBuilder, Method, Request, Response, StatusCode};
use url::Url;

use crate::problem::{Failure, MCP_FAILED};

const MAX_HOPS: usize = 5;

/// A client that names the program.
pub(crate) fn builder() -> ClientBuilder {
    // The workspace builds TLS with ring only, which rustls marks as old for lacking PQ suites. An
    // error only says that a provider is already installed.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let client = ClientBuilder::new().user_agent("flecten/0.1.0");
    // A server may run on this computer.
    match fl_config::system_proxy() {
        Some(choose) => client.proxy(reqwest::Proxy::custom(move |url| choose(url.as_str()))),
        None => client,
    }
}

/// A client that leaves redirects to `within_origin`.
pub(crate) fn origin_client() -> Result<reqwest::Client> {
    builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|error| Error::internal(error.to_string()))
}

/// The operating system refused the connection or found no way to the address.
fn refused(error: &reqwest::Error) -> bool {
    let mut source = std::error::Error::source(error);
    while let Some(cause) = source {
        let code = cause
            .downcast_ref::<std::io::Error>()
            .and_then(std::io::Error::raw_os_error);
        if code.is_some() {
            return error.is_connect();
        }
        source = cause.source();
    }
    false
}

/// The answer never came. The address stays out of the text: a query can hold a key.
pub(crate) fn network_error(error: reqwest::Error) -> Error {
    let error = error.without_url();
    if error.is_timeout() {
        return Error::new(codes::TIMEOUT, "Request timed out");
    }
    if refused(&error) {
        // The words of the system are in the language of the computer.
        return Failure::Unreachable
            .error("Unable to connect. Is the computer able to access the url?");
    }
    let mut text = error.to_string();
    let mut source = std::error::Error::source(&error);
    while let Some(cause) = source {
        let cause_text = cause.to_string();
        if !text.contains(&cause_text) {
            text = format!("{text}: {cause_text}");
        }
        source = cause.source();
    }
    Failure::Unreachable.error(text)
}

fn is_redirect(status: StatusCode) -> bool {
    matches!(status.as_u16(), 301 | 302 | 303 | 307 | 308)
}

/// Where a redirect that stays inside the origin of its request leads.
fn next_hop(response: &Response) -> Option<Url> {
    let location = response.headers().get(LOCATION)?.to_str().ok()?;
    let target = response.url().join(location).ok()?;
    (target.origin() == response.url().origin()).then_some(target)
}

/// Sends `request` and follows redirects inside its origin only, so headers and tokens reach no
/// other address. A followed redirect keeps the method and the body, as 307 and 308 do; with
/// `strict` the ones that would change a method are not followed. A redirect that is not followed
/// is the answer.
pub(crate) async fn follow(
    client: &reqwest::Client,
    request: Request,
    strict: bool,
) -> Result<Response> {
    let changes_method = strict && request.method() != Method::GET;
    let (mut request, mut hops) = (request, 0);
    loop {
        let next = request.try_clone();
        let response = client.execute(request).await.map_err(network_error)?;
        let status = response.status();
        let kept = is_redirect(status) && !(changes_method && status.as_u16() < 307);
        match (next_hop(&response), next) {
            (Some(target), Some(mut next)) if kept && hops < MAX_HOPS => {
                *next.url_mut() = target;
                request = next;
                hops += 1;
            }
            _ => return Ok(response),
        }
    }
}

/// `follow` for a server that must not lead elsewhere.
pub(crate) async fn within_origin(client: &reqwest::Client, request: Request) -> Result<Response> {
    let response = follow(client, request, false).await?;
    if is_redirect(response.status()) && response.headers().contains_key(LOCATION) {
        return Err(Error::new(
            MCP_FAILED,
            "MCP redirect to another address refused",
        ));
    }
    Ok(response)
}

/// The body up to `max` bytes; the rest is not read.
pub(crate) async fn read_start(response: Response, max: usize) -> String {
    let mut bytes = Vec::new();
    let mut body = response.bytes_stream();
    while let Some(Ok(chunk)) = body.next().await {
        bytes.extend_from_slice(&chunk[..chunk.len().min(max - bytes.len())]);
        if bytes.len() == max {
            break;
        }
    }
    fl_base::strings::lossy(bytes)
}

/// The whole body, or an error when it is larger than `max` bytes.
pub(crate) async fn read_all(response: Response, max: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut body = response.bytes_stream();
    while let Some(chunk) = body.next().await {
        bytes.extend_from_slice(&chunk.map_err(network_error)?);
        if bytes.len() > max {
            return Err(Error::new(
                codes::TOO_LARGE,
                format!("The answer exceeds {max} bytes"),
            ));
        }
    }
    Ok(bytes)
}

/// The type of a body without its parameters, in lower case.
pub(crate) fn media_type(headers: &HeaderMap) -> Option<String> {
    let value = headers.get(reqwest::header::CONTENT_TYPE)?.to_str().ok()?;
    Some(value.split(';').next()?.trim().to_ascii_lowercase())
}

/// Adds the headers of the settings.
pub(crate) fn add_headers<'a>(
    headers: &mut HeaderMap,
    added: impl Iterator<Item = (&'a String, &'a String)>,
) -> Result<()> {
    for (name, value) in added {
        let invalid = || Error::invalid(format!("The header \"{name}\" is not valid"));
        let key = HeaderName::from_bytes(name.as_bytes()).map_err(|_| invalid())?;
        headers.insert(key, HeaderValue::from_str(value).map_err(|_| invalid())?);
    }
    Ok(())
}

/// Encrypted, or never leaves this computer.
pub(crate) fn is_private(url: &Url) -> bool {
    let local = url.host_str().is_some_and(|host| {
        matches!(host, "127.0.0.1" | "localhost" | "[::1]") || host.ends_with(".localhost")
    });
    url.scheme() == "https" || (url.scheme() == "http" && local)
}
