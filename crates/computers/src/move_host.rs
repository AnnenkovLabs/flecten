//! What a move needs from the daemon around it, and the requests of its steps.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use fl_base::{Abort, BoxFuture, Error, Result};
use fl_move::{move_error, moves_dir};
use fl_proto_services::computers::ComputerStatus;
use fl_proto_services::moves::MoveErrorCode;
use serde_json::{Value, json};

use crate::connection::{Call, Connection};
use crate::move_peer::{has_space, make_folder, remove_folder, remove_package};
use crate::move_store::{End, Journal, MoveStore};
use crate::util::offline;

pub(crate) const ASK: Duration = Duration::from_secs(2 * 60);
const PEER: Duration = Duration::from_secs(60);

/// The folder a command runs in.
pub(crate) struct Folder {
    pub(crate) cwd: String,
    pub(crate) projectless: bool,
}

/// The added computers and the runtimes of folders, here or on one of them.
pub(crate) trait Peers: Send + Sync {
    fn connection(&self, location: &str) -> Option<Arc<Connection>>;

    /// A command of the runtime of a folder, here (no location) or on an added computer.
    fn request(
        &self,
        location: Option<&str>,
        folder: &Folder,
        command: Value,
        limit: Duration,
    ) -> BoxFuture<'static, Result<String>>;
}

pub(crate) struct MoveHost {
    pub(crate) profile: PathBuf,
    pub(crate) stop: Abort,
    pub(crate) peers: Arc<dyn Peers>,
    pub(crate) store: MoveStore,
    pub(crate) changed: Box<dyn Fn() + Send + Sync>,
    pub(crate) refresh: Box<dyn Fn() + Send + Sync>,
}

impl MoveHost {
    pub(crate) fn connection_of(&self, location: &str) -> Result<Arc<Connection>> {
        self.peers.connection(location).ok_or_else(|| {
            move_error(
                MoveErrorCode::Offline,
                "The computer is no longer in the list.",
            )
        })
    }

    pub(crate) fn online(&self, location: &str) -> bool {
        self.peers
            .connection(location)
            .is_some_and(|connection| connection.status() == ComputerStatus::Online)
    }
}

/// The reply of a runtime. A move error is final: nothing is left to find out.
pub(crate) fn ask(
    peers: &dyn Peers,
    location: Option<&str>,
    folder: &Folder,
    command: Value,
    limit: Duration,
    signal: &Abort,
) -> BoxFuture<'static, Result<Value>> {
    // A computer that goes away must not leave the move waiting out the whole time limit.
    let down = location
        .and_then(|location| peers.connection(location))
        .map(|connection| connection.down.subscribe());
    let work = peers.request(location, folder, command, limit);
    let signal = signal.clone();
    Box::pin(async move {
        let gone = async {
            if let Some(mut down) = down
                && down.changed().await.is_ok()
            {
                return;
            }
            std::future::pending::<()>().await;
        };
        let text = tokio::select! {
            text = work => text?,
            reason = signal.cancelled() => return Err(reason),
            () = gone => return Err(offline()),
        };
        let reply: Value = serde_json::from_str(&text)?;
        let ok = reply["ok"]
            .as_bool()
            .ok_or_else(|| Error::invalid("The reply says nothing."))?;
        if ok {
            return Ok(reply);
        }
        let message = reply["error"].as_str().unwrap_or("The command failed.");
        match fl_base::json::from_value::<MoveErrorCode>(reply["code"].clone()) {
            Ok(code) => Err(move_error(code, message)),
            Err(_) => Err(Error::internal(message.to_owned())),
        }
    })
}

/// `POST /api/computer/moves/<path>` and the like on an added computer.
async fn peer(
    host: &MoveHost,
    location: &str,
    method: reqwest::Method,
    path: &str,
    body: Option<Value>,
    signal: &Abort,
) -> Result<Value> {
    let mut call =
        Call::new(method, format!("/api/computer/moves/{path}")).until(signal.with_timeout(PEER));
    if let Some(body) = body {
        call = call.json(&body);
    }
    let reply = host.connection_of(location)?.call(call).await?;
    if !reply.ok() {
        return Err(Error::internal(format!(
            "The computer answered {}.",
            reply.status()
        )));
    }
    reply.json().await
}

/// Makes the folder for a chat that has none at the target.
pub(crate) async fn make_target(
    host: &MoveHost,
    journal: &Journal,
    signal: &Abort,
) -> Result<String> {
    let id = &journal.mv.id;
    let source = journal.mv.from.cwd.clone().unwrap_or_default();
    let Some(location) = &journal.mv.to.location else {
        let cwd = make_folder(&host.profile, id, &source).await?;
        return Ok(cwd.to_string_lossy().into_owned());
    };
    let path = format!("{id}/folder");
    let body = Some(json!({ "name": source }));
    let post = reqwest::Method::POST;
    let made = peer(host, location, post, &path, body, signal).await?;
    made["cwd"]
        .as_str()
        .filter(|cwd| !cwd.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| Error::invalid("The computer made no folder."))
}

pub(crate) async fn room_there(host: &MoveHost, journal: &Journal, signal: &Abort) -> Result<bool> {
    let total = journal.mv.total;
    let Some(location) = &journal.mv.to.location else {
        return has_space(&host.profile, total);
    };
    let body = Some(json!({ "bytes": total }));
    let post = reqwest::Method::POST;
    let space = peer(host, location, post, &journal.mv.id, body, signal).await?;
    space["ok"]
        .as_bool()
        .ok_or_else(|| Error::invalid("The computer told no free space."))
}

async fn remove_local(profile: &Path, id: &str, folder: bool) -> Result<()> {
    remove_package(profile, id).await?;
    if folder {
        remove_folder(profile, id, None).await?;
    }
    Ok(())
}

/// The package of one side and, after a failure, the folder made for the move. Best effort:
/// packages without a journal are removed a day later.
pub(crate) async fn remove_side(host: &MoveHost, journal: &Journal, end: End, failed: bool) {
    let id = &journal.mv.id;
    let folder = failed && journal.new_folder && end == End::To;
    let Some(location) = &journal.end(end).location else {
        let _ = remove_local(&host.profile, id, folder).await;
        return;
    };
    if host.online(location) {
        let path = if folder {
            format!("{id}?failed=1")
        } else {
            id.clone()
        };
        let delete = reqwest::Method::DELETE;
        let _ = peer(host, location, delete, &path, None, &host.stop).await;
    }
}

/// The package folder of a move on this computer.
pub(crate) fn package(host: &MoveHost, id: &str) -> Result<PathBuf> {
    moves_dir(&host.profile, id)
}
