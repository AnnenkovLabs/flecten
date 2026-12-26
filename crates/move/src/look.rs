//! What the person should know before moving. Reads only.

use std::path::Path;
use std::time::Duration;

use fl_base::paths::session_paths;
use fl_base::{Abort, Result};
use fl_events::EventKind;
use fl_ports::MoveHost;
use fl_proto_services::moves::{MoveErrorCode, MoveLook};
use fl_store::events::read_tolerant;
use fl_store::queue::load_queue;

use crate::error::move_code;
use crate::folder_state::{find_repo, head_ref, merging, shadow_folder};
use crate::inspect::{check_submodules, includable, inspect_folder};
use crate::settle::Scratch;

/// As `provider/model`, the way a computer lists its connected models.
async fn last_model(cwd: &Path, session_id: &str) -> Result<Option<String>> {
    let read = read_tolerant(&session_paths(cwd, session_id)?.events).await?;
    Ok(read
        .envelopes
        .iter()
        .rev()
        .find_map(|envelope| match &envelope.event.kind {
            EventKind::ModelSelected(choice) => {
                Some(format!("{}/{}", choice.provider, choice.model))
            }
            EventKind::SessionStarted(started) => {
                Some(format!("{}/{}", started.provider, started.model))
            }
            _ => None,
        }))
}

async fn inspect(host: &dyn MoveHost, path: &Path, look: &mut MoveLook) -> Result<()> {
    let abort = Abort::timeout(Duration::from_secs(60));
    let scratch = Scratch::new()?;
    let Some(repo) = find_repo(path, &abort).await? else {
        let folder = shadow_folder(path, &scratch.0, &abort).await?;
        inspect_folder(&folder).await?;
        look.ignored = includable(&folder).await?;
        return Ok(());
    };
    if merging(&repo).await? {
        look.problems.push(MoveErrorCode::Merge);
    }
    if let Err(error) = check_submodules(&repo, None).await {
        look.problems.push(move_code(&error).ok_or(error)?);
    }
    let status = [
        "status",
        "--porcelain",
        "-z",
        "--untracked-files=all",
        "--no-renames",
    ];
    look.changed = repo.git.list(&status).await?.len() as u64;
    look.branch = head_ref(&repo)
        .await?
        .map(|name| name.trim_start_matches("refs/heads/").to_owned());
    look.repository = host.repository_of(path.to_owned()).await;
    look.ignored = includable(&repo).await?;
    Ok(())
}

pub(crate) async fn look_at(
    host: &dyn MoveHost,
    folder: &Path,
    session_id: &str,
    title: String,
    problems: Vec<MoveErrorCode>,
) -> Result<MoveLook> {
    let cwd = host.cwd();
    let mut look = MoveLook {
        problems,
        title,
        branch: None,
        changed: 0,
        repository: None,
        ignored: Vec::new(),
        queued: 0,
        model: None,
    };
    if let Err(error) = inspect(host, folder, &mut look).await {
        look.problems.push(move_code(&error).ok_or(error)?);
    }
    look.ignored.truncate(200);
    look.queued = load_queue(&cwd, session_id).map_or(0, |queue| queue.items.len() as u64);
    look.model = last_model(&cwd, session_id).await?;
    Ok(look)
}
