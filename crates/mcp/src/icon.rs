//! Pictures of servers and tools, always as `data:` URLs that passed a size and type check.

use std::path::Path;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use fl_base::{BoxFuture, fs, task, utf16};
use futures_util::StreamExt;
use reqwest::header::CONTENT_TYPE;
use serde::Deserialize;
use url::Url;

use crate::web;

const TYPES: [&str; 6] = [
    "image/png",
    "image/jpeg",
    "image/webp",
    "image/svg+xml",
    "image/x-icon",
    "image/vnd.microsoft.icon",
];
const MAX_BYTES: usize = 128 * 1024;
/// Extensions and registry entries carry large app icons.
const MAX_FILE: u64 = 1024 * 1024;
const MAX_TOOL_ICON: usize = 32 * 1024;
const MAX_ATTEMPTS: usize = 3;
const SERVICE_LABELS: [&str; 5] = ["mcp", "api", "www", "app", "server"];

/// A picture as a server lists it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct McpIconSource {
    pub src: String,
    #[serde(default)]
    pub theme: Option<String>,
}

fn inline_icon(src: &str, limit: usize) -> Option<String> {
    let rest = src.strip_prefix("data:")?;
    let allowed = TYPES
        .iter()
        .filter_map(|kind| rest.strip_prefix(kind))
        .any(|rest| rest.starts_with([';', ',']));
    (allowed && utf16::len(src) <= limit).then(|| src.to_owned())
}

/// The icon of a tool. It is never downloaded: only one the server already sent inline is shown.
pub fn mcp_tool_icon(icons: &[McpIconSource]) -> Option<String> {
    icons
        .iter()
        .find_map(|icon| inline_icon(&icon.src, MAX_TOOL_ICON))
}

fn data_url(kind: &str, bytes: &[u8]) -> String {
    format!("data:{kind};base64,{}", STANDARD.encode(bytes))
}

/// Nothing personal goes along, so a site may send its picture from another address.
async fn download(src: &str) -> Option<String> {
    let url = Url::parse(src).ok()?;
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    let client = web::builder()
        .https_only(true)
        .timeout(Duration::from_secs(5))
        .build()
        .ok()?;
    let response = client.get(url).send().await.ok()?.error_for_status().ok()?;
    let given = response.headers().get(CONTENT_TYPE)?.to_str().ok()?;
    let given = given.split(';').next()?.trim().to_ascii_lowercase();
    let kind = TYPES.into_iter().find(|kind| *kind == given)?;
    let mut bytes = Vec::new();
    let mut body = response.bytes_stream();
    while let Some(chunk) = body.next().await {
        bytes.extend_from_slice(&chunk.ok()?);
        if bytes.len() > MAX_BYTES {
            return None;
        }
    }
    Some(data_url(kind, &bytes))
}

/// The icon of the site behind an address: `mcp.example.com` belongs to `example.com`.
pub fn mcp_site_icon(address: &str) -> Option<String> {
    let url = Url::parse(address).ok()?;
    let mut labels: Vec<&str> = url.host_str()?.split('.').collect();
    while labels.len() > 2 && SERVICE_LABELS.contains(&labels[0]) {
        labels.remove(0);
    }
    (labels.len() > 1).then(|| format!("https://{}/favicon.ico", labels.join(".")))
}

/// The saved picture of a server, for one that sends none itself: a file or an address.
pub fn mcp_saved_icon(source: &str) -> BoxFuture<'static, Option<String>> {
    let source = source.to_owned();
    Box::pin(async move { saved_icon(&source).await })
}

async fn saved_icon(source: &str) -> Option<String> {
    let path = Path::new(source);
    if !path.is_absolute() {
        return download(source).await;
    }
    // Opening a pipe would wait for its writer.
    if !path.is_file() {
        return None;
    }
    let kind = match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        _ => return None,
    };
    let path = path.to_owned();
    let read = Box::new(move || fs::read_bounded(&path, MAX_FILE));
    let bytes = task::blocking("mcp-icon", read).await.ok()?;
    Some(data_url(kind, &bytes))
}

/// The first usable icon of a server. A missing picture is not worth a log line.
pub(crate) async fn server_icon(icons: &[McpIconSource]) -> Option<String> {
    let (light, other): (Vec<_>, Vec<_>) = icons
        .iter()
        .partition(|icon| icon.theme.as_deref() == Some("light"));
    for icon in other.into_iter().chain(light).take(MAX_ATTEMPTS) {
        let found = if icon.src.starts_with("data:") {
            inline_icon(&icon.src, MAX_BYTES.div_ceil(3) * 4 + 64)
        } else {
            download(&icon.src).await
        };
        if found.is_some() {
            return found;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use fl_base::testing::temp_dir;

    use super::*;

    fn icon(src: &str, theme: Option<&str>) -> McpIconSource {
        McpIconSource {
            src: src.into(),
            theme: theme.map(str::to_owned),
        }
    }

    #[test]
    fn a_tool_shows_only_a_small_inline_picture_of_a_known_type() {
        let good = "data:image/png;base64,AAAA";
        let large = format!("data:image/png;base64,{}", "A".repeat(MAX_TOOL_ICON));
        let icons = [
            icon("https://example.com/a.png", None),
            icon("data:text/html,<b>", None),
            icon("data:image/pngx;base64,AAAA", None),
            icon(&large, None),
            icon(good, None),
        ];
        assert_eq!(mcp_tool_icon(&icons).as_deref(), Some(good));
        assert_eq!(mcp_tool_icon(&icons[..4]), None);
    }

    #[test]
    fn the_site_of_a_service_address_gives_the_icon() {
        let site = |address| mcp_site_icon(address);
        assert_eq!(
            site("https://mcp.example.com/sse").as_deref(),
            Some("https://example.com/favicon.ico")
        );
        assert_eq!(
            site("https://api.mcp.example.com").as_deref(),
            Some("https://example.com/favicon.ico")
        );
        assert_eq!(
            site("https://docs.example.com").as_deref(),
            Some("https://docs.example.com/favicon.ico")
        );
        assert_eq!(site("http://localhost:3000"), None);
        assert_eq!(site("no address"), None);
    }

    #[tokio::test]
    async fn a_dark_or_neutral_picture_goes_before_a_light_one() {
        let icons = [
            icon("data:image/png,light", Some("light")),
            icon("data:image/png,dark", Some("dark")),
        ];
        assert_eq!(
            server_icon(&icons).await.as_deref(),
            Some("data:image/png,dark")
        );
        assert_eq!(
            server_icon(&[icon("http://example.com/a.png", None)]).await,
            None
        );
    }

    #[tokio::test]
    async fn a_saved_picture_is_read_from_a_file_of_a_known_type() {
        let dir = temp_dir();
        let path = dir.join("Logo.PNG");
        std::fs::write(&path, b"abc").unwrap();
        assert_eq!(
            saved_icon(path.to_str().unwrap()).await.as_deref(),
            Some("data:image/png;base64,YWJj")
        );
        let other = dir.join("logo.txt");
        std::fs::write(&other, b"abc").unwrap();
        assert_eq!(saved_icon(other.to_str().unwrap()).await, None);
        std::fs::write(&path, vec![0; MAX_FILE as usize + 1]).unwrap();
        assert_eq!(saved_icon(path.to_str().unwrap()).await, None);
    }
}
