//! Ends a move on the computer the chat was on.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use fl_base::paths::temp_dir;
use fl_base::{Abort, BoxFuture, Result, hash};
use fl_events::queue::SerializedQueue;
use fl_exec::sandbox::SandboxManager;
use fl_ports::MoveHost;
use fl_proto_services::moves::{MoveLeft, MoveMarkState, MovePeer};
use fl_store::queue::save_queue;

use crate::folder::moves_dir;
use crate::folder_state::{create, find_repo, head};
use crate::mark::{Mark, read_mark, write_mark};
use crate::snapshot::snapshot;

/// The computer a chat leaves.
#[derive(Clone)]
pub struct SettleHost {
    pub cwd: PathBuf,
    pub profile: PathBuf,
    pub sandboxes: SandboxManager,
    pub host: Arc<dyn MoveHost>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettleOutcome {
    Left,
    Stayed,
}

#[derive(Clone, Debug)]
pub struct SettleInput {
    pub session_id: String,
    pub move_id: String,
    pub outcome: SettleOutcome,
    pub to: Option<MovePeer>,
}

/// A new folder for a moment, for what git needs beside a folder it only reads.
pub(crate) struct Scratch(pub PathBuf);

impl Scratch {
    pub(crate) fn new() -> Result<Self> {
        let path = temp_dir().join(format!("flecten-move-{}", hash::uuid()));
        create(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The folder a chat works in: its sandbox or the project.
pub(crate) fn work_folder(sandboxes: &SandboxManager, cwd: &Path, session_id: &str) -> PathBuf {
    sandboxes
        .for_session(session_id)
        .map_or_else(|| cwd.to_owned(), |record| record.path.into())
}

/// The state of the folder of a chat that leaves without having packed it: a move taken back.
async fn departure(folder: &Path) -> Result<Option<MoveLeft>> {
    let abort = Abort::timeout(Duration::from_secs(10 * 60));
    let Some(repo) = find_repo(folder, &abort).await? else {
        return Ok(None);
    };
    let Some(tip) = head(&repo).await? else {
        return Ok(None);
    };
    let scratch = Scratch::new()?;
    let tree = snapshot(&repo, &scratch.0.join("index"), &[]).await?.work;
    Ok(Some(MoveLeft {
        folder: folder.to_string_lossy().into_owned(),
        tip,
        tree,
    }))
}

/// Settles the chat the way the move ended. Repeats change nothing.
pub fn settle_move(host: SettleHost, input: SettleInput) -> BoxFuture<'static, Result<()>> {
    Box::pin(async move {
        let SettleInput {
            session_id,
            move_id,
            outcome,
            to,
        } = input;
        let cwd = &host.cwd;
        let mark = read_mark(cwd, &session_id)?;
        let open = |mark: &Mark| {
            mark.kept.mark.id == move_id && mark.kept.mark.state != MoveMarkState::Left
        };
        if let Some(mut mark) = mark.filter(open) {
            let arrived = mark.kept.mark.state == MoveMarkState::Arrived;
            match outcome {
                SettleOutcome::Stayed if mark.kept.mark.state == MoveMarkState::Leaving => {
                    let previous = mark.previous.map(|kept| Mark {
                        kept: *kept,
                        previous: None,
                    });
                    write_mark(cwd, &session_id, previous).await?;
                }
                SettleOutcome::Stayed => {}
                SettleOutcome::Left => {
                    // A copy that arrived is the older one when the other computer kept the chat
                    // after all.
                    if arrived {
                        host.host.release(&session_id).await?;
                        let folder = work_folder(&host.sandboxes, cwd, &session_id);
                        mark.kept.mark.left = departure(&folder).await?;
                    }
                    mark.kept.mark.state = MoveMarkState::Left;
                    if let Some(to) = to {
                        mark.kept.mark.peer = to;
                    }
                    mark.previous = None;
                    write_mark(cwd, &session_id, Some(mark)).await?;
                    // The queue travelled with the chat.
                    let empty = SerializedQueue {
                        version: 1,
                        items: Vec::new(),
                    };
                    save_queue(cwd, &session_id, empty).await?;
                }
            }
        }
        let _ = fs::remove_dir_all(moves_dir(&host.profile, &move_id)?);
        Ok(())
    })
}
