//! The package files of a move, and carrying them between two computers.

use std::collections::HashMap;
use std::io::SeekFrom;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use fl_base::{Abort, BoxFuture, Error, Result};
use fl_daemon_core::{ProblemCode, refuse};
use fl_proto_services::moves::{MoveFile, MoveFileName};
use futures_util::{Stream, StreamExt};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

use crate::connection::{Call, Connection};
use crate::util::lock;

/// The most one request carries, in either direction.
pub const CHUNK: usize = 8 * 1024 * 1024;
const CHUNK_TIMEOUT: Duration = Duration::from_secs(5 * 60);

static WRITING: LazyLock<Mutex<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>> =
    LazyLock::new(Mutex::default);

pub(crate) async fn size_of(path: &Path) -> u64 {
    tokio::fs::metadata(path)
        .await
        .map_or(0, |found| found.len())
}

/// Appends only when the file has exactly `offset` bytes, and answers whether it did and the size.
/// What arrived before a lost connection stays, so the next try starts behind it.
pub(crate) async fn append<E: std::fmt::Display>(
    path: &Path,
    offset: u64,
    mut pieces: impl Stream<Item = std::result::Result<axum::body::Bytes, E>> + Unpin,
) -> Result<(bool, u64)> {
    let writing = Arc::clone(lock(&WRITING).entry(path.to_owned()).or_default());
    let _turn = writing.lock().await;
    if let Some(parent) = path.parent() {
        let mut folders = tokio::fs::DirBuilder::new();
        folders.recursive(true);
        #[cfg(unix)]
        folders.mode(0o700);
        folders.create(parent).await?;
    }
    let mut options = tokio::fs::OpenOptions::new();
    options.append(true).create(true);
    #[cfg(unix)]
    options.mode(0o600);
    let mut file = options.open(path).await?;
    let mut size = file.metadata().await?.len();
    if size != offset {
        return Ok((false, size));
    }
    let mut taken = 0;
    while let Some(piece) = pieces.next().await {
        let piece = piece.map_err(|error| Error::internal(error.to_string()))?;
        taken += piece.len();
        if taken > CHUNK {
            return Err(refuse(413, ProblemCode::TooLarge, "a chunk exceeds 8 MiB"));
        }
        file.write_all(&piece).await?;
        file.flush().await?;
        size += piece.len() as u64;
    }
    Ok((true, size))
}

/// At most one chunk of the file from `offset`.
pub(crate) async fn read_chunk(path: &Path, offset: u64) -> Result<Vec<u8>> {
    let mut file = tokio::fs::File::open(path).await?;
    file.seek(SeekFrom::Start(offset)).await?;
    let mut bytes = Vec::new();
    file.take(CHUNK as u64).read_to_end(&mut bytes).await?;
    Ok(bytes)
}

/// One end of a transfer: the package folder here, or the one on an added computer.
pub(crate) enum Side {
    Local(PathBuf),
    Peer(Arc<Connection>, String),
}

async fn peer_call(
    connection: &Connection,
    id: &str,
    method: reqwest::Method,
    file: MoveFileName,
    offset: u64,
    body: Option<Vec<u8>>,
    signal: &Abort,
) -> Result<Vec<u8>> {
    // A request into a network that is gone would otherwise wait out its whole time limit.
    let mut down = connection.down.subscribe();
    let limit = signal.with_timeout(CHUNK_TIMEOUT);
    let path = format!("/api/computer/moves/{id}/{}?offset={offset}", file.as_str());
    let mut call = Call::new(method, path).until(limit);
    if let Some(body) = body {
        call.headers
            .push(("content-type", "application/octet-stream".to_owned()));
        call.body = Some(body.into());
    }
    let work = async {
        let reply = connection.call(call).await?;
        if !reply.ok() && reply.status() != 409 {
            return Err(Error::internal(format!(
                "The computer answered {}.",
                reply.status()
            )));
        }
        crate::http::bytes(reply.response, &reply.signal).await
    };
    tokio::select! {
        result = work => result,
        _ = down.changed() => Err(crate::util::offline()),
    }
}

impl Side {
    async fn write(
        &self,
        file: MoveFileName,
        offset: u64,
        bytes: Vec<u8>,
        signal: &Abort,
    ) -> Result<u64> {
        match self {
            Side::Local(folder) => {
                let piece = Ok::<_, Error>(axum::body::Bytes::from(bytes));
                let pieces = futures_util::stream::iter([piece]);
                Ok(append(&folder.join(file.as_str()), offset, pieces).await?.1)
            }
            Side::Peer(connection, id) => {
                let method = reqwest::Method::PUT;
                let answer =
                    peer_call(connection, id, method, file, offset, Some(bytes), signal).await?;
                let answer: serde_json::Value = serde_json::from_slice(&answer)?;
                answer["size"]
                    .as_u64()
                    .ok_or_else(|| Error::invalid("The computer told no size."))
            }
        }
    }

    async fn size(&self, file: MoveFileName, signal: &Abort) -> Result<u64> {
        match self {
            Side::Local(folder) => Ok(size_of(&folder.join(file.as_str())).await),
            // An empty write changes nothing and tells how much is there already.
            Side::Peer(..) => self.write(file, 0, Vec::new(), signal).await,
        }
    }

    async fn read(&self, file: MoveFileName, offset: u64, signal: &Abort) -> Result<Vec<u8>> {
        match self {
            Side::Local(folder) => read_chunk(&folder.join(file.as_str()), offset).await,
            Side::Peer(connection, id) => {
                let method = reqwest::Method::GET;
                peer_call(connection, id, method, file, offset, None, signal).await
            }
        }
    }
}

/// Carries the files over, going on behind what the other side already has.
pub(crate) fn transfer<'a>(
    files: &'a [MoveFile],
    from: Side,
    to: Side,
    signal: &'a Abort,
    progress: &'a (dyn Fn(u64) + Send + Sync),
) -> BoxFuture<'a, Result<()>> {
    Box::pin(async move {
        let mut done = 0;
        for file in files {
            let mut offset = to.size(file.name, signal).await?;
            while offset < file.bytes {
                signal.check()?;
                progress(done + offset);
                let chunk = from.read(file.name, offset, signal).await?;
                if chunk.is_empty() {
                    return Err(Error::invalid("The package is shorter than its manifest."));
                }
                offset = to.write(file.name, offset, chunk, signal).await?;
            }
            if offset != file.bytes {
                return Err(Error::invalid(
                    "The package there does not match its manifest.",
                ));
            }
            done += file.bytes;
            progress(done);
        }
        Ok(())
    })
}
