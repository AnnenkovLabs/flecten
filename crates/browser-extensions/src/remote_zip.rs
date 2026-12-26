//! Reads chosen entries of a remote zip with HTTP Range requests, without fetching the rest.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use fl_base::{Abort, BoxFuture, Error, Result, hash};
use futures_util::{StreamExt, stream};

use crate::http::{self, fetch_range};
use crate::links::{Link, entry_path, place_links};
use crate::zip::{self, ZipEntry};

const MERGE_GAP: u64 = 1024 * 1024;
const GROUP_LIMIT: u64 = 24 * 1024 * 1024;
const PARALLEL: usize = 4;
/// Limits on what a server may make the program hold before the archive is checked.
const MAX_CENTRAL: u64 = 16 * 1024 * 1024;
const MAX_SPAN: u64 = 512 * 1024 * 1024;
const MAX_ENTRY: u64 = 1024 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct ZipIndex {
    pub url: String,
    pub size: u64,
    /// SHA-256 of the central directory, which names the size and CRC of every entry.
    pub sha256: String,
    pub entries: Vec<ZipEntry>,
}

pub fn read_zip_index(url: &str, signal: &Abort) -> BoxFuture<'static, Result<ZipIndex>> {
    let url = url.to_owned();
    let signal = signal.clone();
    Box::pin(async move {
        let not_zip = || Error::invalid(format!("Not a zip file: {url}"));
        let damaged = || Error::invalid(format!("Damaged zip index: {url}"));
        // GitHub's storage refuses a suffix range, so the size comes first.
        let total = fetch_range(&url, 0, 1, &signal, None).await?.total;
        if total < 22 {
            return Err(not_zip());
        }
        let from = total.saturating_sub(zip::END_SEARCH);
        let tail = fetch_range(&url, from, total - from, &signal, None).await?;
        let end = zip::find_end(&tail.bytes).ok_or_else(not_zip)?;
        // shortcut: no zip64 (4 GiB or 65535 entries), add its end record if an archive grows past that.
        if end.count == 0xffff || end.start == 0xffff_ffff {
            return Err(Error::invalid(format!("Zip64 is not supported: {url}")));
        }
        if end.length == 0 || end.length > MAX_CENTRAL || end.start + end.length > total {
            return Err(damaged());
        }
        let central = fetch_range(&url, end.start, end.length, &signal, None).await?;
        let mut entries = zip::entries(&central.bytes, end.count).ok_or_else(damaged)?;
        entries.sort_by_key(|entry| entry.offset);
        let mut next = end.start;
        for entry in entries.iter_mut().rev() {
            if entry.offset >= next || entry.size > MAX_ENTRY || next - entry.offset > MAX_SPAN {
                return Err(damaged());
            }
            entry.end = next;
            next = entry.offset;
        }
        Ok(ZipIndex {
            url,
            size: total,
            sha256: hash::sha256_hex(&central.bytes),
            entries,
        })
    })
}

/// Neighbouring entries share one request.
pub(crate) fn group_entries(entries: Vec<ZipEntry>) -> Vec<Vec<ZipEntry>> {
    let mut groups: Vec<Vec<ZipEntry>> = Vec::new();
    for entry in entries {
        if let Some(group) = groups.last_mut()
            && let (Some(first), Some(last)) = (group.first(), group.last())
            && entry.offset.saturating_sub(last.end) < MERGE_GAP
            && entry.end - first.offset <= GROUP_LIMIT
        {
            group.push(entry);
            continue;
        }
        groups.push(vec![entry]);
    }
    groups
}

fn span(group: &[ZipEntry]) -> (u64, u64) {
    match (group.first(), group.last()) {
        (Some(first), Some(last)) => (first.offset, last.end - first.offset),
        _ => (0, 0),
    }
}

/// Writes one group; its links are returned, to be made at the end.
fn write_group(target: &Path, group: &[ZipEntry], data: &[u8]) -> Result<Vec<Link>> {
    let base = span(group).0;
    let mut links = Vec::new();
    for entry in group {
        let path = entry_path(target, &entry.name)?;
        let folder = |path: &Path| {
            fs::create_dir_all(path).map_err(|error| Error::file("create", path, error))
        };
        if entry.name.ends_with('/') {
            folder(&path)?;
            continue;
        }
        let content = zip::content(entry, data, (entry.offset - base) as usize)?;
        folder(path.parent().unwrap_or(target))?;
        if entry.is_link() {
            let to = String::from_utf8_lossy(&content).into_owned();
            links.push(Link { path, to });
        } else {
            fs::write(&path, &content).map_err(|error| Error::file("write", &path, error))?;
            #[cfg(unix)]
            if entry.mode & 0o777 != 0 {
                use std::os::unix::fs::PermissionsExt;
                let mode = fs::Permissions::from_mode(entry.mode & 0o777);
                fs::set_permissions(&path, mode)
                    .map_err(|error| Error::file("write", &path, error))?;
            }
        }
    }
    Ok(links)
}

/// Unpacks the wanted entries into `target`; `progress` gets the received and the total bytes.
pub fn extract_zip(
    index: &ZipIndex,
    target: &Path,
    wanted: Option<&(dyn Fn(&ZipEntry) -> bool + Sync)>,
    signal: &Abort,
    progress: Arc<dyn Fn(u64, u64) + Send + Sync>,
) -> BoxFuture<'static, Result<()>> {
    let entries = index
        .entries
        .iter()
        .filter(|entry| wanted.is_none_or(|wanted| wanted(entry)))
        .cloned()
        .collect();
    let groups = group_entries(entries);
    let url = index.url.clone();
    let target: PathBuf = target.to_owned();
    let signal = signal.child();
    Box::pin(async move {
        let total: u64 = groups.iter().map(|group| span(group).1).sum();
        let received = Arc::new(AtomicU64::new(0));
        let mut parts = stream::iter(groups)
            .map(|group| {
                let (url, target, signal) = (url.clone(), target.clone(), signal.clone());
                let (received, progress) = (received.clone(), progress.clone());
                Box::pin(async move {
                    let (from, length) = span(&group);
                    let count: http::OnBytes = Arc::new(move |bytes| {
                        let now = received.fetch_add(bytes, Ordering::Relaxed) + bytes;
                        progress(now, total);
                    });
                    let part = fetch_range(&url, from, length, &signal, Some(count)).await?;
                    tokio::task::spawn_blocking(move || write_group(&target, &group, &part.bytes))
                        .await
                        .map_err(|error| Error::internal(error.to_string()))?
                }) as BoxFuture<'static, Result<Vec<Link>>>
            })
            .buffer_unordered(PARALLEL);
        let mut links = Vec::new();
        let mut failed = None;
        // Every started part ends before the caller may remove the folder.
        while let Some(part) = parts.next().await {
            match part {
                Ok(found) => links.extend(found),
                Err(error) => {
                    signal.cancel();
                    failed.get_or_insert(error);
                }
            }
        }
        match failed {
            Some(error) => Err(error),
            None => place_links(&target, &links),
        }
    })
}
