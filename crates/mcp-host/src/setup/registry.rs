//! The public MCP registry.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use fl_base::time::now_ms;
use fl_base::{Error, Result, utf16};
use fl_mcp::mcp_saved_icon;
use fl_proto::mcp::McpDraft;
use futures_util::future::join_all;
use indexmap::IndexMap;
use serde::Deserialize;
use serde_json::Value;
use tokio::time::Instant;

use super::draft::draft_id;
use super::server_json::registry_drafts;
use super::source::{Which, installed};

const URL_BASE: &str = "https://registry.modelcontextprotocol.io/v0.1/servers";
const TIMEOUT: Duration = Duration::from_secs(8);
const MAX_BYTES: usize = 4 * 1024 * 1024;
const CACHE_SIZE: usize = 100;
const CACHE_MS: i64 = 60 * 60 * 1000;
/// The results on the first screen get their pictures; a slow one is left out rather than waited for.
const PICTURES: usize = 20;
const PICTURES_WAIT: Duration = Duration::from_millis(1500);

/// By query: when it was answered and with what.
type Cache = IndexMap<String, (i64, Vec<McpDraft>)>;

static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

#[derive(Deserialize)]
struct Answer {
    servers: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    #[serde(default)]
    server: Value,
    #[serde(rename = "_meta")]
    meta: Option<Meta>,
}

#[derive(Deserialize)]
struct Meta {
    #[serde(rename = "io.modelcontextprotocol.registry/official")]
    official: Option<Official>,
}

#[derive(Deserialize)]
struct Official {
    status: String,
}

/// The drafts of the active servers of an answer of the registry, with distinct ids.
pub fn parse_registry_answer(text: &str, which: Which<'_>) -> Result<Vec<McpDraft>> {
    let answer: Answer = fl_base::json::from_str(text)?;
    let mut taken = HashSet::new();
    let active = answer.servers.into_iter().filter(|entry| {
        let official = entry.meta.as_ref().and_then(|meta| meta.official.as_ref());
        official.is_some_and(|official| official.status == "active")
    });
    let mut drafts: Vec<McpDraft> = active
        .flat_map(|entry| registry_drafts(&entry.server, which))
        .collect();
    for draft in &mut drafts {
        draft.id = draft_id(&draft.id, &taken);
        taken.insert(draft.id.clone());
    }
    Ok(drafts)
}

async fn download(search: &str) -> Result<String> {
    // An error only says that a provider is already installed.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let client = reqwest::Client::builder()
        .user_agent("flecten/0.1.0")
        .redirect(reqwest::redirect::Policy::none())
        .timeout(TIMEOUT)
        .build()
        .map_err(|error| Error::internal(error.to_string()))?;
    let url = url::Url::parse_with_params(
        URL_BASE,
        [("search", search), ("version", "latest"), ("limit", "50")],
    )
    .map_err(|error| Error::internal(error.to_string()))?;
    let failed = |error: reqwest::Error| Error::internal(error.without_url().to_string());
    let mut response = client.get(url).send().await.map_err(failed)?;
    if !response.status().is_success() {
        let status = response.status().as_u16();
        return Err(Error::internal(format!(
            "The MCP registry answered {status}"
        )));
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(failed)? {
        if body.len() + chunk.len() > MAX_BYTES {
            return Err(Error::internal("The MCP registry answer is too large"));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(fl_base::strings::lossy(body))
}

async fn add_pictures(drafts: &mut [McpDraft]) {
    let sources: HashSet<String> = drafts
        .iter()
        .take(PICTURES)
        .filter_map(|draft| draft.icon_source.clone())
        .collect();
    let deadline = Instant::now() + PICTURES_WAIT;
    let loads = sources.into_iter().map(|source| async move {
        let icon = tokio::time::timeout_at(deadline, mcp_saved_icon(&source))
            .await
            .ok()
            .flatten();
        Some((source, icon?))
    });
    let pictures: HashMap<String, String> = join_all(loads).await.into_iter().flatten().collect();
    for draft in drafts.iter_mut().take(PICTURES) {
        let icon = draft
            .icon_source
            .as_ref()
            .and_then(|source| pictures.get(source));
        draft.icon = icon.cloned().or(draft.icon.take());
    }
}

pub(crate) async fn search_registry(query: &str) -> Result<Vec<McpDraft>> {
    let search = fl_base::strings::trim(query);
    if utf16::len(search) < 3 {
        return Ok(Vec::new());
    }
    let cache = || CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    let now = now_ms();
    if let Some((at, drafts)) = cache().as_ref().and_then(|cache| cache.get(search))
        && now - at < CACHE_MS
    {
        return Ok(drafts.clone());
    }
    let mut drafts = parse_registry_answer(&download(search).await?, &installed)?;
    add_pictures(&mut drafts).await;
    let mut kept = cache();
    let kept = kept.get_or_insert_default();
    kept.shift_remove(search);
    kept.insert(search.to_owned(), (now, drafts.clone()));
    if kept.len() > CACHE_SIZE {
        kept.shift_remove_index(0);
    }
    Ok(drafts)
}
