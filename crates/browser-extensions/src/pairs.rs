//! Which add-on in one store is which extension in the other.

use std::collections::HashMap;
use std::path::PathBuf;

use fl_base::{Abort, Result, time, utf16};
use fl_proto_services::browser_extensions::{ExtensionCandidate, ExtensionSource};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use url::form_urlencoded;

use crate::http::Fetch;
use crate::sources::encoded;

const MAPPINGS: &str = "https://services.addons.mozilla.org/api/v5/addons/browser-mappings/?browser=chrome&page_size=100";
const SEARCH: &str = "https://addons.mozilla.org/api/v5/addons/search/";
const DAY_MS: i64 = 86_400_000;
const MAX_PAGES: usize = 20;

#[derive(Deserialize)]
struct Page {
    next: Option<String>,
    results: Vec<Pair>,
}

#[derive(Deserialize)]
struct Pair {
    extension_id: String,
    addon_guid: String,
}

#[derive(Serialize, Deserialize)]
struct Cache {
    at: i64,
    pairs: Vec<(String, String)>,
}

fn addon_page(slug: &str) -> String {
    format!(
        "https://addons.mozilla.org/firefox/addon/{}/",
        encoded(slug)
    )
}

async fn json<T: DeserializeOwned>(url: String, signal: &Abort, get: &dyn Fetch) -> Result<T> {
    let bytes = get.get(url, signal.clone()).await?;
    Ok(fl_base::json::from_str(&String::from_utf8_lossy(&bytes))?)
}

async fn fetch_pairs(signal: &Abort, get: &dyn Fetch) -> Result<Vec<(String, String)>> {
    let mut pairs = Vec::new();
    let mut url = Some(MAPPINGS.to_owned());
    for _ in 0..MAX_PAGES {
        let Some(next) = url else { break };
        let page: Page = json(next, signal, get).await?;
        pairs.extend(
            page.results
                .into_iter()
                .map(|pair| (pair.extension_id, pair.addon_guid)),
        );
        // Only Mozilla may say where the list goes on.
        url = page
            .next
            .filter(|url| url.starts_with("https://services.addons.mozilla.org/"));
    }
    Ok(pairs)
}

/// Mozilla's own list of pairs, kept for a day; a stale copy beats none.
async fn read(file: &PathBuf, signal: &Abort, get: &dyn Fetch) -> Result<HashMap<String, String>> {
    let cached: Option<Cache> = std::fs::read_to_string(file)
        .ok()
        .and_then(|text| fl_base::json::from_str(&text).ok());
    let pairs = match cached {
        Some(cache) if time::now_ms() - cache.at < DAY_MS => cache.pairs,
        cached => match fetch_pairs(signal, get).await {
            Ok(pairs) => {
                let cache = Cache {
                    at: time::now_ms(),
                    pairs,
                };
                let text = serde_json::to_vec(&cache)?;
                fl_base::fs::write_atomic(file, text, Some(0o600), signal).await?;
                cache.pairs
            }
            Err(_) => {
                signal.check()?;
                cached.map(|cache| cache.pairs).unwrap_or_default()
            }
        },
    };
    Ok(pairs.into_iter().collect())
}

/// The other store's address for a store build, when Mozilla names one.
pub(crate) async fn address(
    file: &PathBuf,
    source: ExtensionSource,
    key: &str,
    signal: &Abort,
    get: &dyn Fetch,
) -> Result<Option<String>> {
    Ok(match source {
        ExtensionSource::Folder => None,
        ExtensionSource::FirefoxAddOns => {
            let pairs = read(file, signal, get).await?;
            pairs
                .into_iter()
                .find(|pair| pair.1 == key)
                .map(|pair| pair.0)
        }
        ExtensionSource::ChromeWebStore => {
            let pairs = read(file, signal, get).await?;
            pairs.get(key).map(|guid| addon_page(guid))
        }
    })
}

#[derive(Deserialize)]
struct Found {
    results: Vec<Addon>,
}

#[derive(Deserialize)]
struct Addon {
    slug: String,
    name: HashMap<String, Option<String>>,
    default_locale: String,
    authors: Vec<Author>,
    average_daily_users: u64,
}

#[derive(Deserialize)]
struct Author {
    name: String,
}

/// Add-ons with a similar name, for someone to choose from; never picked by the program.
pub(crate) async fn search_addons(
    name: &str,
    signal: &Abort,
    get: &dyn Fetch,
) -> Result<Vec<ExtensionCandidate>> {
    let query = form_urlencoded::Serializer::new(String::new())
        .append_pair("q", utf16::head(name, 100))
        .append_pair("type", "extension")
        .append_pair("app", "firefox")
        .append_pair("page_size", "5")
        .finish();
    let found: Found = json(format!("{SEARCH}?{query}"), signal, get).await?;
    Ok(found
        .results
        .into_iter()
        .filter(|addon| !addon.slug.is_empty())
        .take(5)
        .map(|addon| {
            let name = ["en-US", &addon.default_locale]
                .iter()
                .find_map(|locale| addon.name.get(*locale)?.as_deref())
                .unwrap_or(&addon.slug);
            let authors: Vec<&str> = addon.authors.iter().map(|a| a.name.as_str()).collect();
            ExtensionCandidate {
                from: addon_page(&addon.slug),
                name: utf16::head(name, 200).to_owned(),
                author: utf16::head(&authors.join(", "), 200).to_owned(),
                users: addon.average_daily_users,
            }
        })
        .collect())
}
