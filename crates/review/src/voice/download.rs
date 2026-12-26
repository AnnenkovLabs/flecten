//! A pinned file from the network, continued where an earlier attempt stopped.

use std::path::{Path, PathBuf};
use std::time::Duration;

use fl_base::{Abort, Error, Result};
use fl_provider_wire::{
    HeaderValue, HttpErrors, HttpRequest, ProviderFetchOptions, create_provider_fetch,
};
use futures_util::StreamExt;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const STALL: Duration = Duration::from_secs(60);

pub(super) fn size_of(path: &Path) -> Option<u64> {
    std::fs::metadata(path).ok().map(|meta| meta.len())
}

/// shortcut: Windows has no free-space check; a full disk fails the write instead.
fn check_space(folder: &Path, needed: u64) -> Result<()> {
    #[cfg(unix)]
    {
        let disk = rustix::fs::statvfs(folder)
            .map_err(|error| Error::file("measure", folder, error.into()))?;
        let missing = needed.saturating_sub(disk.f_bavail * disk.f_frsize);
        if missing > 0 {
            return Err(Error::invalid(format!(
                "Not enough disk space: {} MB more needed.",
                missing.div_ceil(1_000_000)
            )));
        }
    }
    let _ = (folder, needed);
    Ok(())
}

async fn hash_of(path: &Path, hasher: &mut Sha256, signal: &Abort) -> Result<()> {
    let failed = |error| Error::file("read", path, error);
    let mut file = tokio::fs::File::open(path).await.map_err(failed)?;
    let mut chunk = vec![0; 1 << 16];
    loop {
        signal.check()?;
        match file.read(&mut chunk).await.map_err(failed)? {
            0 => return Ok(()),
            read => hasher.update(&chunk[..read]),
        }
    }
}

/// A file with a fixed size and hash.
pub(super) struct Download<'a> {
    pub url: String,
    pub path: &'a Path,
    pub bytes: u64,
    pub sha256: &'a str,
}

/// Downloads a pinned file, continuing the `.part` an earlier attempt left.
/// shortcut: two workspaces downloading one file at once spoil the part, and the hash rejects it;
/// move setup to the daemon if that happens in practice.
pub(super) async fn download(
    file: Download<'_>,
    signal: &Abort,
    progress: &(dyn Fn(u64) + Send + Sync),
) -> Result<()> {
    let Download {
        url,
        path,
        bytes,
        sha256,
    } = file;
    if size_of(path) == Some(bytes) {
        return Ok(());
    }
    let folder = path.parent().unwrap_or(path);
    tokio::fs::create_dir_all(folder)
        .await
        .map_err(|error| Error::file("create", folder, error))?;
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    let failed = |error| Error::file("write", &part, error);
    let mut received = size_of(&part).unwrap_or(0);
    if received > bytes {
        tokio::fs::remove_file(&part).await.map_err(failed)?;
        received = 0;
    }
    check_space(folder, bytes - received)?;
    let mut hasher = Sha256::new();
    if received > 0 {
        hash_of(&part, &mut hasher, signal).await?;
    }
    let stalled = || Error::invalid("The download stalled. Try again to continue it.");
    let fetch = create_provider_fetch(ProviderFetchOptions {
        timeout: Some(STALL),
        http_errors: HttpErrors::Answer,
        ..ProviderFetchOptions::default()
    })?;
    let request = |from: u64| {
        let mut request = HttpRequest::get(&url);
        if from > 0
            && let Ok(range) = HeaderValue::from_str(&format!("bytes={from}-"))
        {
            request.headers.insert("range", range);
        }
        fetch.send(request, signal)
    };
    let mut response = request(received).await?;
    if response.status == 416 && received > 0 {
        tokio::fs::remove_file(&part).await.map_err(failed)?;
        received = 0;
        response = request(0).await?;
    }
    if !response.is_ok() {
        return Err(Error::invalid(format!(
            "The download failed ({}). Try again.",
            response.status
        )));
    }
    if response.status != 206 {
        received = 0;
    }
    if received == 0 {
        hasher = Sha256::new();
    }
    let mut options = tokio::fs::OpenOptions::new();
    options.create(true);
    if received > 0 {
        options.append(true);
    } else {
        options.write(true).truncate(true);
    }
    let mut target = options.open(&part).await.map_err(failed)?;
    let mut reported: Option<std::time::Instant> = None;
    let mut broken = None;
    loop {
        let piece = tokio::time::timeout(STALL, response.body.next()).await;
        let chunk = match piece {
            Ok(Some(Ok(chunk))) => chunk,
            Ok(Some(Err(error))) => {
                broken = Some(error);
                break;
            }
            Ok(None) => break,
            Err(_) => {
                broken = Some(stalled());
                break;
            }
        };
        hasher.update(&chunk);
        target.write_all(&chunk).await.map_err(failed)?;
        received += chunk.len() as u64;
        if received > bytes {
            break;
        }
        if reported.is_none_or(|at| at.elapsed() >= Duration::from_millis(200)) {
            reported = Some(std::time::Instant::now());
            progress(received);
        }
    }
    target.flush().await.map_err(failed)?;
    drop(target);
    signal.check()?;
    if let Some(error) = broken {
        return Err(error);
    }
    // A connection that closed early leaves a good beginning to continue from.
    if received < bytes {
        return Err(Error::invalid(
            "The download was interrupted. Try again to continue it.",
        ));
    }
    if received != bytes || fl_base::hash::hex(&hasher.finalize()) != sha256 {
        let _ = tokio::fs::remove_file(&part).await;
        return Err(Error::invalid("The downloaded file is damaged. Try again."));
    }
    tokio::fs::rename(&part, path).await.map_err(failed)
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    /// Serves `content`; without a `Range` header it stops half way and hangs up or stays open.
    async fn server(content: &'static [u8], hang: bool) -> (String, Arc<Mutex<Vec<Option<u64>>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/model", listener.local_addr().unwrap());
        let ranges = Arc::new(Mutex::new(Vec::new()));
        let seen = ranges.clone();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let mut head = vec![0; 4096];
                let read = socket.read(&mut head).await.unwrap();
                let head = String::from_utf8_lossy(&head[..read]).to_lowercase();
                let from = head
                    .lines()
                    .find_map(|l| l.strip_prefix("range: bytes="))
                    .and_then(|r| r.trim_end_matches('-').parse::<u64>().ok());
                seen.lock().unwrap().push(from);
                let body = &content[from.unwrap_or(0) as usize..];
                let status = if from.is_some() {
                    "206 Partial"
                } else {
                    "200 OK"
                };
                let head = format!(
                    "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    body.len()
                );
                socket.write_all(head.as_bytes()).await.unwrap();
                let sent = if from.is_some() {
                    body.len()
                } else {
                    body.len() / 2
                };
                socket.write_all(&body[..sent]).await.unwrap();
                socket.flush().await.unwrap();
                if hang && from.is_none() {
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_secs(60)).await;
                        drop(socket);
                    });
                }
            }
        });
        (url, ranges)
    }

    #[tokio::test]
    async fn a_download_continues_its_part_and_drops_a_damaged_one() {
        const CONTENT: &[u8] = &[7; 10_000];
        let hash = fl_base::hash::sha256_hex(CONTENT);
        let folder = std::env::temp_dir().join(format!("fl-download-{}", fl_base::hash::uuid()));
        let path = folder.join("model.gguf");
        let part = folder.join("model.gguf.part");
        let file = |url: &str| Download {
            url: url.to_owned(),
            path: &path,
            bytes: CONTENT.len() as u64,
            sha256: &hash,
        };

        let (url, ranges) = server(CONTENT, true).await;
        let cancel = Abort::new();
        let stop = cancel.clone();
        let first = download(file(&url), &cancel, &move |_| stop.cancel()).await;
        assert!(first.is_err());
        let kept = size_of(&part).unwrap();
        assert!(kept > 0);
        download(file(&url), &Abort::new(), &|_| {}).await.unwrap();
        assert_eq!(*ranges.lock().unwrap(), [None, Some(kept)]);
        assert_eq!(std::fs::read(&path).unwrap(), CONTENT);

        std::fs::remove_file(&path).unwrap();
        let (url, _) = server(CONTENT, false).await;
        let early = download(file(&url), &Abort::new(), &|_| {}).await;
        assert!(early.is_err());
        assert_eq!(size_of(&part), Some(5_000));

        std::fs::write(&part, "x".repeat(10)).unwrap();
        let damaged = download(file(&url), &Abort::new(), &|_| {})
            .await
            .unwrap_err();
        assert!(damaged.message.contains("damaged"), "{}", damaged.message);
        assert!(!part.exists() && !path.exists());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
