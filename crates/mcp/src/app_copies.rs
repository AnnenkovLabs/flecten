//! Widget pages kept on disk, so an old chat can show them while the server is off.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use fl_base::hash::sha256_hex;
use fl_base::{BoxFuture, Result, fs, json, task};
use fl_proto::mcp::{MAX_MCP_APP_HTML, McpApp};
use serde::{Deserialize, Serialize};

const MAX_COPIES: usize = 200;
/// A page is limited in characters, which take up to six bytes in JSON.
const MAX_FILE: u64 = MAX_MCP_APP_HTML as u64 * 6 + 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct Copy {
    server: String,
    uri: String,
    app: McpApp,
}

fn folder(data: &Path) -> PathBuf {
    data.join("mcp-apps")
}

fn file(data: &Path, server: &str, uri: &str) -> PathBuf {
    let name = sha256_hex(format!("{server}\0{uri}").as_bytes());
    folder(data).join(format!("{name}.json"))
}

fn copies(data: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(folder(data))
        .into_iter()
        .flatten()
        .flatten();
    let paths = entries.map(|entry| entry.path());
    paths
        .filter(|path| path.extension().is_some_and(|kind| kind == "json"))
        .collect()
}

/// A copy that cannot be read counts as missing.
fn load(path: &Path) -> Option<Copy> {
    json::parse_as(&fs::read_text(path, MAX_FILE).ok()?).ok()
}

/// Keeps the page of a widget, and forgets the oldest pages beyond the limit.
pub fn save_app_copy(
    data: &Path,
    server: &str,
    uri: &str,
    app: McpApp,
) -> BoxFuture<'static, Result<()>> {
    let data = data.to_owned();
    let copy = Copy {
        server: server.to_owned(),
        uri: uri.to_owned(),
        app,
    };
    task::blocking(
        "mcp-app-copy",
        Box::new(move || {
            let text = serde_json::to_vec(&copy)?;
            fs::write_atomic_sync(&file(&data, &copy.server, &copy.uri), &text, Some(0o600))?;
            let mut aged: Vec<(SystemTime, PathBuf)> = copies(&data)
                .into_iter()
                .map(|path| {
                    let changed = path.metadata().and_then(|file| file.modified());
                    (changed.unwrap_or(SystemTime::UNIX_EPOCH), path)
                })
                .collect();
            aged.sort();
            for (_, path) in aged.iter().take(aged.len().saturating_sub(MAX_COPIES)) {
                // Another window may have removed it already.
                let _ = std::fs::remove_file(path);
            }
            Ok(())
        }),
    )
}

/// The kept page of a widget.
pub fn read_app_copy(data: &Path, server: &str, uri: &str) -> BoxFuture<'static, Option<McpApp>> {
    let path = file(data, server, uri);
    let read = task::blocking("mcp-app-copy", Box::new(move || Ok(load(&path))));
    Box::pin(async move { Some(read.await.ok()??.app) })
}

/// Forgets the pages of a server.
pub fn remove_app_copies(data: &Path, server: &str) -> BoxFuture<'static, Result<()>> {
    let (data, server) = (data.to_owned(), server.to_owned());
    task::blocking(
        "mcp-app-copy",
        Box::new(move || {
            for path in copies(&data) {
                if load(&path).is_some_and(|copy| copy.server == server) {
                    std::fs::remove_file(path)?;
                }
            }
            Ok(())
        }),
    )
}
