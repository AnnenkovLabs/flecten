//! Unpacks an arriving chat and its files, once, however often it is asked and wherever it is cut.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use fl_base::paths::{remove_project, session_paths};
use fl_base::{Abort, BoxFuture, KeyedSerializer, Result};
use fl_exec::sandbox::SandboxManager;
use fl_ports::MoveHost;
use fl_proto_services::moves::{
    MoveErrorCode, MoveFileName, MoveLanded, MoveManifest, MoveMarkState,
};

use crate::apply::apply;
use crate::arrive::arrive;
use crate::error::{failed, move_error};
use crate::fetch::drop_refs;
use crate::folder::moves_dir;
use crate::folder_state::{create, find_repo};
use crate::journal::Journal;
use crate::mark::{Mark, read_mark};
use crate::pack::describe_file;
use crate::plan::{LandContext, plan};
use crate::receipt::{Pending, Receipt, landed_of, read_receipt, write_receipt};
use crate::undo::undo;

const UNDO_TIMEOUT: Duration = Duration::from_secs(5 * 60);

static MOVES: LazyLock<KeyedSerializer> = LazyLock::new(KeyedSerializer::new);

/// The computer a chat arrives on.
#[derive(Clone)]
pub struct LandHost {
    pub cwd: PathBuf,
    pub profile: PathBuf,
    pub sandboxes: SandboxManager,
    pub host: Arc<dyn MoveHost>,
}

/// Runs between the files and the chat: where a test cuts the process off.
pub type BeforeChat = Box<dyn FnOnce() -> Result<()> + Send>;

fn context(host: &LandHost, manifest: &MoveManifest, abort: &Abort) -> Result<LandContext> {
    let dir = moves_dir(&host.profile, &manifest.id)?;
    let scratch = dir.join("scratch");
    create(&scratch)?;
    Ok(LandContext {
        cwd: host.cwd.clone(),
        profile: host.profile.clone(),
        dir,
        scratch,
        manifest: manifest.clone(),
        abort: abort.clone(),
        sandboxes: host.sandboxes.clone(),
    })
}

/// Taking a land back gets its own time: it must work although that of the landing is up.
async fn take_back(ctx: &mut LandContext, journal: &Journal) -> Result<()> {
    let landing = std::mem::replace(&mut ctx.abort, Abort::timeout(UNDO_TIMEOUT));
    let result = undo(ctx, journal).await;
    ctx.abort = landing;
    result
}

/// A land the last process left open: finished when the chat had arrived, otherwise taken back.
async fn recover(host: &LandHost, id: &str, receipt: Receipt, abort: &Abort) -> Result<Receipt> {
    let Some(Pending { manifest, journal }) = receipt.pending else {
        return Ok(receipt);
    };
    let mark = read_mark(&journal.cwd, &manifest.session_id).ok().flatten();
    let arrived = mark.is_some_and(|mark| {
        mark.kept.mark.state == MoveMarkState::Arrived && mark.kept.mark.id == id
    });
    let mut next = Receipt::default();
    if arrived {
        next.landed = Some(landed_of(id, &manifest.session_id, &journal));
    } else {
        take_back(&mut context(host, &manifest, abort)?, &journal).await?;
    }
    write_receipt(&host.cwd, id, &next)?;
    Ok(next)
}

async fn verify_package(ctx: &LandContext) -> Result<()> {
    let expected: &[MoveFileName] = match ctx.manifest.git {
        Some(_) => &[MoveFileName::Chat, MoveFileName::Code],
        None => &[MoveFileName::Chat],
    };
    if !ctx
        .manifest
        .files
        .iter()
        .map(|file| file.name)
        .eq(expected.iter().copied())
    {
        return Err(failed("The package does not match its description."));
    }
    for file in &ctx.manifest.files {
        let found = describe_file(&ctx.dir, file.name, &ctx.abort).await?;
        if found.bytes != file.bytes || found.sha256 != file.sha256 {
            return Err(failed(format!("{} arrived damaged.", file.name.as_str())));
        }
    }
    Ok(())
}

/// The part of a land that leaves refs and a scratch folder behind.
async fn land(
    host: &LandHost,
    ctx: &mut LandContext,
    mark: Option<Mark>,
    before_chat: Option<BeforeChat>,
) -> Result<MoveLanded> {
    let id = ctx.manifest.id.clone();
    let session_id = ctx.manifest.session_id.clone();
    let mut planned = plan(ctx, mark.as_ref()).await?;
    let manifest = ctx.manifest.clone();
    let save = |journal: &Journal| {
        let pending = Pending {
            manifest: manifest.clone(),
            journal: journal.clone(),
        };
        write_receipt(
            &host.cwd,
            &id,
            &Receipt {
                pending: Some(pending),
                ..Receipt::default()
            },
        )
    };
    save(&planned.journal)?;
    let applied = apply(ctx, &mut planned)
        .await
        .and_then(|()| save(&planned.journal));
    let journal = planned.journal;
    let arrived = match applied {
        Ok(()) => {
            // A cut here leaves the journal for the next call, as a lost process would.
            if let Some(hook) = before_chat {
                hook()?;
            }
            arrive(host, ctx, &journal).await
        }
        Err(error) => Err(error),
    };
    if let Err(error) = arrived {
        take_back(ctx, &journal).await?;
        write_receipt(&host.cwd, &id, &Receipt::default())?;
        return Err(error);
    }
    // The repository around a moved subproject was made to hold it, not to be listed.
    if journal.cwd != host.cwd && !journal.made {
        remove_project(&host.profile, &host.cwd)?;
    }
    // A sandbox the chat had before it left must not claim it again.
    while let Some(bound) = ctx.sandboxes.for_session(&session_id) {
        if Path::new(&bound.path) == journal.folder {
            break;
        }
        ctx.sandboxes.release(&session_id)?;
    }
    let landed = landed_of(&id, &session_id, &journal);
    let receipt = Receipt {
        landed: Some(landed.clone()),
        ..Receipt::default()
    };
    write_receipt(&host.cwd, &id, &receipt)?;
    Ok(landed)
}

fn in_turn<T: Send + 'static>(
    cwd: &Path,
    work: BoxFuture<'static, Result<T>>,
) -> BoxFuture<'static, Result<T>> {
    MOVES.run(&cwd.to_string_lossy(), "move", work, &Abort::new())
}

/// Takes the chat of a package in, or answers how it arrived before.
pub fn land_package(
    host: LandHost,
    manifest: MoveManifest,
    abort: Abort,
    before_chat: Option<BeforeChat>,
) -> BoxFuture<'static, Result<MoveLanded>> {
    let cwd = host.cwd.clone();
    let work = Box::pin(async move {
        let id = manifest.id.clone();
        let receipt = recover(&host, &id, read_receipt(&host.cwd, &id)?, &abort).await?;
        if let Some(landed) = receipt.landed {
            return Ok(landed);
        }
        if receipt.closed == Some(true) {
            return Err(move_error(
                MoveErrorCode::Closed,
                "This move was taken back.",
            ));
        }
        let mut ctx = context(&host, &manifest, &abort)?;
        verify_package(&ctx).await?;
        let mark = read_mark(&host.cwd, &manifest.session_id)?;
        let left = mark
            .as_ref()
            .is_some_and(|mark| mark.kept.mark.state == MoveMarkState::Left);
        if session_paths(&host.cwd, &manifest.session_id)?
            .events
            .exists()
            && !left
        {
            let message = "This computer already has a live copy of the chat.";
            return Err(move_error(MoveErrorCode::Closed, message));
        }
        let landed = land(&host, &mut ctx, mark, before_chat).await;
        let cleanup = Abort::timeout(Duration::from_secs(30));
        if let Some(repo) = find_repo(&host.cwd, &cleanup).await? {
            drop_refs(&repo, &id).await;
        }
        // Until a land is taken back, the files a folder without Git had are only in there.
        if read_receipt(&host.cwd, &id).is_ok_and(|receipt| receipt.pending.is_none()) {
            let _ = fs::remove_dir_all(&ctx.scratch);
        }
        landed
    });
    in_turn(&cwd, work)
}

/// Whether the chat of a move arrived here. With `close` a move that did not never will.
pub fn landed_move(
    host: LandHost,
    id: String,
    close: bool,
    abort: Abort,
) -> BoxFuture<'static, Result<Option<MoveLanded>>> {
    let cwd = host.cwd.clone();
    let work = Box::pin(async move {
        let receipt = recover(&host, &id, read_receipt(&host.cwd, &id)?, &abort).await?;
        if receipt.landed.is_none() && close {
            let closed = Receipt {
                closed: Some(true),
                ..Receipt::default()
            };
            write_receipt(&host.cwd, &id, &closed)?;
        }
        Ok(receipt.landed)
    });
    in_turn(&cwd, work)
}
