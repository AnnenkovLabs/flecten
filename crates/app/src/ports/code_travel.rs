//! Code of led chats that travels between computers.

use std::path::PathBuf;

use fl_base::{Abort, BoxFuture, Error, Result, env};
use fl_exec::sandbox::SandboxApply;
use fl_move::{
    AppliedCode, ApplyCode, LandCode, PackCode, apply_code, commits_of, keep_commit, land_code,
    moves_dir, pack_code, unland_code,
};
use fl_orchestration::{ApplyOrder, CodeTravel, LandOrder, Landed, PackOrder};
use fl_proto_services::chats::Code;

pub(crate) struct Travel;

impl CodeTravel for Travel {
    fn package(&self, id: &str) -> Result<PathBuf> {
        let profile = env::product("PROFILE")
            .map(|profile| profile.trim().to_owned())
            .filter(|profile| !profile.is_empty())
            .ok_or_else(|| Error::invalid("This runtime has no profile folder."))?;
        moves_dir(profile.as_ref(), id)
    }

    fn repository(&self, folder: PathBuf) -> BoxFuture<'static, Option<String>> {
        Box::pin(async move { fl_git::git::repository_of(&folder).await })
    }

    fn commits(&self, folder: PathBuf, signal: Abort) -> BoxFuture<'static, Result<Vec<String>>> {
        Box::pin(async move { commits_of(&folder, &signal).await })
    }

    fn pack(&self, order: PackOrder, signal: Abort) -> BoxFuture<'static, Result<Code>> {
        Box::pin(async move {
            pack_code(&PackCode {
                folder: order.folder,
                dir: order.dir,
                id: order.id,
                known: order.known,
                base: order.base,
                abort: signal,
            })
            .await
        })
    }

    fn keep(
        &self,
        folder: PathBuf,
        chat: String,
        commit: String,
        signal: Abort,
    ) -> BoxFuture<'static, Result<()>> {
        Box::pin(async move { keep_commit(&folder, &chat, &commit, &signal).await })
    }

    fn apply(&self, order: ApplyOrder, signal: Abort) -> BoxFuture<'static, Result<SandboxApply>> {
        Box::pin(async move {
            let applied = apply_code(&ApplyCode {
                folder: order.folder,
                dir: order.dir,
                code: order.code,
                base: order.base,
                abort: signal,
            })
            .await?;
            Ok(match applied {
                AppliedCode::Applied { files } => SandboxApply::Applied {
                    files: files as u64,
                },
                AppliedCode::NoChanges => SandboxApply::NoChanges,
                AppliedCode::Conflict { detail } => SandboxApply::Conflict { detail },
            })
        })
    }

    fn land(&self, order: LandOrder, signal: Abort) -> BoxFuture<'static, Result<Landed>> {
        Box::pin(async move {
            let landed = land_code(&LandCode {
                cwd: order.cwd,
                dir: order.dir,
                code: order.code,
                chat: order.chat,
                title: order.title,
                sandboxes: order.sandboxes,
                abort: signal,
            })
            .await?;
            Ok(Landed {
                folder: landed.folder,
                branch: landed.branch,
            })
        })
    }

    fn unland(
        &self,
        folder: PathBuf,
        work: String,
        signal: Abort,
    ) -> BoxFuture<'static, Result<()>> {
        Box::pin(async move { unland_code(&folder, &work, &signal).await })
    }
}
