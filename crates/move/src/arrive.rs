//! Moves the unpacked session folders into place, the chat itself last.

use std::fs;
use std::path::Path;

use fl_base::fs::write_atomic_sync;
use fl_base::paths::{project_paths, session_paths};
use fl_base::{Error, Result, time};
use fl_proto_services::moves::{MoveFileName, MoveMark, MoveMarkState, MovePeer};
use fl_store::events::MARK_FILE;

use crate::chat::unpack_chat_bundle;
use crate::folder::remember_folder;
use crate::folder_state::create;
use crate::journal::Journal;
use crate::land::LandHost;
use crate::mark::{Mark, MarkKept, Renamed};
use crate::plan::LandContext;

fn base36(mut number: u64) -> String {
    let mut digits = Vec::new();
    loop {
        digits.push(char::from_digit((number % 36) as u32, 36).unwrap_or('0'));
        number /= 36;
        if number == 0 {
            return digits.iter().rev().collect();
        }
    }
}

fn rename(from: &Path, to: &Path) -> Result<()> {
    fs::rename(from, to).map_err(|error| Error::file("rename", from, error))
}

/// Moves the unpacked session folders into place, the chat itself last.
async fn arrive_chat(
    host: &LandHost,
    ctx: &LandContext,
    journal: &Journal,
    staging: &Path,
) -> Result<()> {
    let manifest = &ctx.manifest;
    let session_id = manifest.session_id.as_str();
    let cwd = journal.cwd.as_path();
    let sent = manifest.git.as_ref().and_then(|git| git.branch.clone());
    let bundle = ctx.dir.join(MoveFileName::Chat.as_str());
    let folders =
        unpack_chat_bundle(&bundle, staging, &ctx.scratch, cwd, session_id, &ctx.abort).await?;
    let renamed = journal
        .branch
        .as_ref()
        .filter(|branch| Some(*branch) != sent.as_ref())
        .map(|branch| Renamed {
            from: sent.clone(),
            to: branch.clone(),
        });
    let mark = Mark {
        kept: MarkKept {
            mark: MoveMark {
                id: manifest.id.clone(),
                state: MoveMarkState::Arrived,
                peer: MovePeer {
                    location: None,
                    name: manifest.from.name.clone(),
                    cwd: manifest.from.cwd.clone(),
                },
                at: time::now_iso(),
                left: None,
            },
            submodules: Some(manifest.git.as_ref().is_some_and(|git| git.submodules)),
            renamed,
            carried: None,
        },
        previous: None,
    };
    let text = format!("{}\n", serde_json::to_string(&mark)?);
    let mark_file = staging.join("sessions").join(session_id).join(MARK_FILE);
    write_atomic_sync(&mark_file, text.as_bytes(), Some(0o600))?;
    if cwd == host.cwd && session_paths(cwd, session_id)?.session.exists() {
        host.host.delete_session(session_id).await?;
    }
    let state = project_paths(cwd).flecten;
    create(&state.join("sessions"))?;
    let worker = format!("{session_id}_worker");
    let others = folders
        .iter()
        .map(String::as_str)
        .filter(|id| *id != session_id);
    for id in others.chain([session_id]) {
        let target = session_paths(cwd, id)?.session;
        if target.exists() {
            // The Worker of the old copy goes to the trash; anything else there is not this chat's.
            if id != worker {
                continue;
            }
            let trash = state.join("trash");
            create(&trash)?;
            let stamp = base36(time::now_ms().unsigned_abs());
            rename(&target, &trash.join(format!("{id}-{stamp}")))?;
        }
        rename(&staging.join("sessions").join(id), &target)?;
    }
    Ok(())
}

pub(crate) async fn arrive(host: &LandHost, ctx: &LandContext, journal: &Journal) -> Result<()> {
    ctx.abort.check()?;
    if journal.cwd != host.cwd {
        create(&journal.cwd)?;
        remember_folder(&host.profile, &journal.cwd).await?;
    }
    let state = project_paths(&journal.cwd).flecten;
    let staging = state
        .join("moves")
        .join(format!("{}.staging", ctx.manifest.id));
    let arrived = arrive_chat(host, ctx, journal, &staging).await;
    let _ = fs::remove_dir_all(&staging);
    arrived
}
