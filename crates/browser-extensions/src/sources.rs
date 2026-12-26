//! Where an extension comes from, and its bytes for the two stores.

use std::path::{Path, PathBuf};

use fl_base::{Abort, Error, Result, hash, paths};
use serde::Deserialize;
use url::{Url, form_urlencoded};

use crate::http::Fetch;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    ChromeWebStore { id: String },
    FirefoxAddOns { slug: String },
    Folder { path: PathBuf },
}

/// Chrome ids are 32 letters from `a` to `p`.
fn is_chrome_id(text: &str) -> bool {
    text.len() == 32 && text.bytes().all(|letter| (b'a'..=b'p').contains(&letter))
}

fn decoded(segment: &str) -> String {
    let pair = format!("s={}", segment.replace('+', "%2B").replace('&', "%26"));
    form_urlencoded::parse(pair.as_bytes())
        .next()
        .map(|found| found.1.into_owned())
        .unwrap_or_default()
}

pub(crate) fn encoded(text: &str) -> String {
    let plus: String = form_urlencoded::byte_serialize(text.as_bytes()).collect();
    plus.replace('+', "%20")
}

pub fn parse_source(from: &str) -> Result<Source> {
    let text = from.trim();
    if is_chrome_id(text) {
        return Ok(Source::ChromeWebStore { id: text.into() });
    }
    if text.starts_with("https://") || text.starts_with("http://") {
        let url = Url::parse(text).map_err(|_| Error::invalid("Invalid URL"))?;
        let parts: Vec<&str> = url
            .path()
            .split('/')
            .filter(|part| !part.is_empty())
            .collect();
        match url.host_str() {
            Some("chromewebstore.google.com" | "chrome.google.com") => {
                if let Some(id) = parts.iter().find(|part| is_chrome_id(part)) {
                    return Ok(Source::ChromeWebStore { id: (*id).into() });
                }
            }
            Some("addons.mozilla.org") => {
                let slug = parts
                    .iter()
                    .position(|&part| part == "addon")
                    .and_then(|at| parts.get(at + 1));
                // An add-on id in braces arrives percent encoded.
                if let Some(slug) = slug {
                    return Ok(Source::FirefoxAddOns {
                        slug: decoded(slug),
                    });
                }
            }
            _ => {}
        }
        return Err(Error::invalid(
            "Give a Chrome Web Store or addons.mozilla.org address of one extension, or a folder.",
        ));
    }
    let path = match text.strip_prefix("~/") {
        Some(rest) => paths::home_dir().join(rest),
        None => PathBuf::from(text),
    };
    Ok(Source::Folder {
        path: paths::resolve(Path::new(&path)),
    })
}

/// The newest CRX of an extension, from the address Chrome itself updates from.
pub(crate) async fn chrome_crx(id: &str, signal: &Abort, get: &dyn Fetch) -> Result<Vec<u8>> {
    let query = form_urlencoded::Serializer::new(String::new())
        .append_pair("response", "redirect")
        // Newer than any release, so that no version is withheld for being too new.
        .append_pair("prodversion", "999.0.0.0")
        .append_pair("acceptformat", "crx3")
        .append_pair("x", &format!("id={id}&uc"))
        .finish();
    let url = format!("https://clients2.google.com/service/update2/crx?{query}");
    let bytes = get.get(url, signal.clone()).await?;
    if bytes.is_empty() {
        return Err(Error::invalid(
            "The Chrome Web Store has no extension with this id.",
        ));
    }
    Ok(bytes)
}

#[derive(Deserialize)]
struct Addon {
    guid: String,
    current_version: Version,
}

#[derive(Deserialize)]
struct Version {
    file: File,
}

#[derive(Deserialize)]
struct File {
    url: String,
    hash: String,
}

/// The newest XPI of an add-on, checked against the SHA-256 the store's API names.
pub(crate) async fn firefox_xpi(
    slug: &str,
    signal: &Abort,
    get: &dyn Fetch,
) -> Result<(String, Vec<u8>)> {
    let api = format!(
        "https://addons.mozilla.org/api/v5/addons/addon/{}/",
        encoded(slug)
    );
    let addon: Addon = fl_base::json::from_str(&String::from_utf8_lossy(
        &get.get(api, signal.clone()).await?,
    ))?;
    let File { url, hash: sum } = addon.current_version.file;
    if addon.guid.is_empty() || addon.guid.len() > 200 || !sum.starts_with("sha256:") {
        return Err(Error::invalid("The store gave an unusable answer."));
    }
    if Url::parse(&url).map_or(true, |url| url.scheme() != "https") {
        return Err(Error::invalid("The store gave an unsafe address."));
    }
    let bytes = get.get(url, signal.clone()).await?;
    if format!("sha256:{}", hash::sha256_hex(&bytes)) != sum {
        return Err(Error::invalid(
            "The downloaded add-on does not match the store's checksum.",
        ));
    }
    Ok((addon.guid, bytes))
}
