//! Pictures from data and from result links, and requests that each make one.

use base64::Engine;
use base64::alphabet::STANDARD;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use bytes::Bytes;
use fl_base::{Abort, BoxFuture, Result};
use fl_events::image::image_media_type;
use futures_util::future::join_all;
use reqwest::Url;
use reqwest::header::{HeaderMap, LOCATION};

use crate::context::ImageContext;
use crate::error::{empty, invalid};
use crate::http::{kind_of_status, read_bytes};
use crate::request::Call;
use crate::types::{GeneratedImage, ImageOutcome, ImageService};

const MAX_IMAGE_BYTES: usize = 64 * 1024 * 1024;
const MAX_REDIRECTS: usize = 4;

const LENIENT: GeneralPurpose = GeneralPurpose::new(
    &STANDARD,
    GeneralPurposeConfig::new()
        .with_decode_padding_mode(DecodePaddingMode::Indifferent)
        .with_decode_allow_trailing_bits(true),
);

/// Base64 as services send it: with line breaks, without padding or URL safe.
pub(crate) fn decode_base64(text: &str) -> Vec<u8> {
    let mut clean: Vec<u8> = text
        .bytes()
        .take_while(|byte| *byte != b'=')
        .filter_map(|byte| match byte {
            b'-' => Some(b'+'),
            b'_' => Some(b'/'),
            byte if byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/') => Some(byte),
            _ => None,
        })
        .collect();
    if clean.len() % 4 == 1 {
        clean.pop();
    }
    LENIENT.decode(clean).unwrap_or_default()
}

pub(crate) fn image_of(bytes: impl Into<Bytes>) -> Result<GeneratedImage> {
    let bytes = bytes.into();
    let media_type = image_media_type(&bytes)
        .ok_or_else(|| empty("the service returned a file that is not a picture"))?;
    Ok(GeneratedImage {
        bytes,
        media_type,
        revised_prompt: None,
    })
}

/// A picture from base64 or a data URI.
pub(crate) fn decode_image(data: &str) -> Result<GeneratedImage> {
    let text = match data.strip_prefix("data:") {
        Some(rest) => rest.split_once(',').map_or(data, |(_, text)| text),
        None => data,
    };
    image_of(decode_base64(text))
}

/// The key only ever goes to the service itself, never to an address found in its answer.
pub(crate) fn same_host(service: &ImageService, url: &str, domain: Option<&str>) -> bool {
    let (Ok(target), Ok(own)) = (Url::parse(url), Url::parse(&service.base_url)) else {
        return false;
    };
    if target.origin() == own.origin() {
        return true;
    }
    domain.is_some_and(|domain| {
        let inside = |url: &Url| {
            url.host_str()
                .is_some_and(|host| host.ends_with(&format!(".{domain}")))
        };
        target.scheme() == "https" && inside(&own) && inside(&target)
    })
}

/// Fetches a result link without credentials. Links expire, so this runs right away.
pub(crate) async fn download(
    context: &ImageContext,
    service: &ImageService,
    link: &str,
) -> Result<GeneratedImage> {
    let image = fetch_picture(context, service, link).await?;
    context.arrived();
    Ok(image)
}

async fn fetch_picture(
    context: &ImageContext,
    service: &ImageService,
    link: &str,
) -> Result<GeneratedImage> {
    if link.starts_with("data:") {
        return decode_image(link);
    }
    let not_a_url = || invalid("the picture link is not a valid URL");
    let mut url = Url::parse(link).map_err(|_| not_a_url())?;
    for _ in 0..=MAX_REDIRECTS {
        if url.scheme() != "https" && !same_host(service, url.as_str(), None) {
            let host = url.host_str().unwrap_or_default();
            return Err(invalid(format!(
                "refused an insecure picture link to {host}"
            )));
        }
        let response = context
            .fetch(&Call::get(url.as_str(), HeaderMap::new()))
            .await?;
        let status = response.status();
        let next = response
            .headers()
            .get(LOCATION)
            .and_then(|value| value.to_str().ok());
        if let Some(next) = next.filter(|_| status.is_redirection()) {
            url = url.join(next).map_err(|_| not_a_url())?;
            continue;
        }
        if !status.is_success() {
            let code = status.as_u16();
            let message = format!("the finished picture could not be downloaded ({code})");
            return Err(kind_of_status(code).error(message));
        }
        return image_of(read_bytes(context, response, MAX_IMAGE_BYTES).await?);
    }
    Err(invalid("too many redirects while downloading the picture"))
}

/// Keeps the pictures that arrived; fails with the first failure when none did.
fn gather(results: Vec<Result<GeneratedImage>>) -> Result<ImageOutcome> {
    let mut outcome = ImageOutcome::default();
    let mut first = None;
    for result in results {
        match result {
            Ok(image) => outcome.images.push(image),
            Err(error) => {
                outcome
                    .notes
                    .push(format!("One picture failed: {}", error.message));
                first.get_or_insert(error);
            }
        }
    }
    match first {
        Some(error) if outcome.images.is_empty() => Err(error),
        _ => Ok(outcome),
    }
}

/// Downloads all links at once and keeps what arrived.
pub(crate) async fn download_all(
    context: &ImageContext,
    service: &ImageService,
    links: &[String],
) -> Result<ImageOutcome> {
    gather(join_all(links.iter().map(|link| download(context, service, link))).await)
}

/// Runs one request per picture at once and keeps whatever arrived.
pub(crate) async fn each<F>(
    context: &ImageContext,
    count: usize,
    make: impl FnMut(usize) -> F,
) -> Result<ImageOutcome>
where
    F: Future<Output = Result<GeneratedImage>>,
{
    let requests = (0..count).map(make).map(|request| async {
        let image = request.await?;
        context.arrived();
        Ok(image)
    });
    gather(join_all(requests).await)
}

/// Stops a remote job on the service when the person cancels, time runs out, or nobody waits.
pub(crate) async fn cancellable<T>(
    context: &ImageContext,
    stop: BoxFuture<'static, ()>,
    work: impl Future<Output = Result<T>>,
) -> Result<T> {
    let mut guard = Stop(Some(stop), context.signal.clone());
    let result = work.await;
    if !guard.1.is_aborted() {
        guard.0 = None;
    }
    result
}

struct Stop(Option<BoxFuture<'static, ()>>, Abort);

impl Drop for Stop {
    fn drop(&mut self) {
        if let Some(stop) = self.0.take()
            && tokio::runtime::Handle::try_current().is_ok()
        {
            fl_base::task::spawn("image-cancel", stop);
        }
    }
}
