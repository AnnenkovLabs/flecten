//! The runtime side of moving a chat: the `chat.move.*` commands.

use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use fl_base::{Abort, BoxFuture, Error, KeyedSerializer, Result, env, time};
use fl_config::load_config;
use fl_events::storage::SessionSummary;
use fl_exec::sandbox::{SANDBOX_WAIT, SandboxManager, SandboxManagerOptions};
use fl_ports::{CommandInput, CommandTable, Handler, MoveHost, Reply, reply};
use fl_proto::Validate;
use fl_proto_services::moves::{MoveErrorCode, MoveMarkState, MovePeer};
use fl_store::events::{assert_session_id, read_summary, with_session_index};
use serde::de::DeserializeOwned;
use serde_json::json;

use crate::error::{failed, move_error};
use crate::folder::moves_dir;
use crate::inputs::{Land, Landed, Outcome, Pack, Settle};
use crate::land::{LandHost, land_package, landed_move};
use crate::lookups::{commits, known, look};
use crate::mark::{Mark, MarkKept, read_mark, write_mark};
use crate::pack::{PackInput, build_package};
use crate::settle::{SettleHost, SettleInput, SettleOutcome, settle_move, work_folder};

/// The commands of this crate.
pub const MOVE_COMMANDS: [&str; 7] = [
    "chat.move.commits",
    "chat.move.known",
    "chat.move.land",
    "chat.move.landed",
    "chat.move.look",
    "chat.move.pack",
    "chat.move.settle",
];

pub(crate) const MAX_COMMITS: usize = 4000;
const LONG: Duration = Duration::from_secs(10 * 60);
pub(crate) const LOOKUP: Duration = Duration::from_secs(60);

/// Packing and settling of one chat take turns: a settle that overtook a packing still under way
/// would be written over by it, and the chat would stay `leaving`.
static CHATS: LazyLock<KeyedSerializer> = LazyLock::new(KeyedSerializer::new);

/// The handlers of `MOVE_COMMANDS`.
pub fn move_commands(host: Arc<dyn MoveHost>) -> CommandTable {
    let handler: Arc<dyn Handler> = Arc::new(
        move |input: CommandInput| -> BoxFuture<'static, Result<Reply>> {
            Box::pin(run(Arc::clone(&host), input))
        },
    );
    let mut table = CommandTable::new();
    for name in MOVE_COMMANDS {
        table.on(name, Arc::clone(&handler));
    }
    table
}

fn read<T: DeserializeOwned>(input: &CommandInput) -> Result<T> {
    fl_base::json::read(input.to_value())
        .map_err(|error| Error::invalid(format!("{}: {error}", input.kind())))
}

pub(crate) fn check(ok: bool, key: &str) -> Result<()> {
    match ok {
        true => Ok(()),
        false => Err(Error::invalid(format!("{key} is invalid"))),
    }
}

pub(crate) fn is_commit(text: &str) -> bool {
    matches!(text.len(), 40 | 64) && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn profile() -> Result<PathBuf> {
    env::product("PROFILE")
        .map(|path| path.trim().to_owned())
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| failed("This runtime has no profile folder."))
}

pub(crate) async fn sandboxes(host: &Arc<dyn MoveHost>) -> Result<SandboxManager> {
    let cwd = host.cwd();
    let explicit = env::product("CONFIG").map(PathBuf::from);
    let config = load_config(&cwd, explicit.as_deref()).await?;
    let trusted = Arc::clone(host);
    Ok(SandboxManager::new(SandboxManagerOptions {
        project: cwd,
        root: config
            .sandboxes
            .and_then(|sandboxes| sandboxes.root)
            .map(PathBuf::from),
        ports: None,
        trusted: Some(Arc::new(move || trusted.trusted())),
    }))
}

pub(crate) async fn summary(cwd: &Path, session_id: &str) -> Result<SessionSummary> {
    assert_session_id(session_id)?;
    read_summary(cwd, session_id)
        .await?
        .ok_or_else(|| failed("There is no such chat in this folder."))
}

fn busy() -> Error {
    move_error(
        MoveErrorCode::Busy,
        "Finish or stop the work of this chat first.",
    )
}

async fn release(host: &Arc<dyn MoveHost>, session_id: &str) -> Result<()> {
    if host.is_working(session_id) {
        return Err(busy());
    }
    host.release(session_id).await?;
    // The list of chats is written before the session folder is read for the package.
    with_session_index(&host.cwd(), Box::new(|_| Ok(()))).await
}

async fn pack(host: Arc<dyn MoveHost>, input: Pack) -> Result<Reply> {
    let cwd = host.cwd();
    let Pack {
        session_id,
        move_id,
        known,
        to,
        include,
    } = input;
    let title = summary(&cwd, &session_id).await?.title;
    let mark = read_mark(&cwd, &session_id)?;
    let again = mark.as_ref().is_some_and(|mark| {
        mark.kept.mark.state == MoveMarkState::Leaving && mark.kept.mark.id == move_id
    });
    let held = mark
        .as_ref()
        .is_some_and(|mark| mark.kept.mark.state != MoveMarkState::Arrived);
    if host.is_lines_home() || (held && !again) {
        return Err(move_error(MoveErrorCode::Fixed, "This chat cannot move."));
    }
    let previous: Option<MarkKept> = match mark {
        Some(mark) if again => mark.previous.map(|kept| *kept),
        mark => mark.map(|mark| mark.kept),
    };
    let restored = previous.clone().map(|kept| Mark {
        kept,
        previous: None,
    });
    let mut leaving = Mark {
        kept: MarkKept {
            mark: fl_proto_services::moves::MoveMark {
                id: move_id.clone(),
                state: MoveMarkState::Leaving,
                peer: MovePeer {
                    location: to.location,
                    name: to.name,
                    cwd: String::new(),
                },
                at: time::now_iso(),
                left: None,
            },
            submodules: None,
            renamed: previous.as_ref().and_then(|kept| kept.renamed.clone()),
            carried: Some(include.clone()),
        },
        previous: previous.clone().map(Box::new),
    };
    // The mark goes first: from here on nothing new starts, and what had started shows as busy.
    write_mark(&cwd, &session_id, Some(leaving.clone())).await?;
    let packed = async {
        release(&host, &session_id).await?;
        let input = PackInput {
            cwd: cwd.clone(),
            folder: work_folder(&sandboxes(&host).await?, &cwd, &session_id),
            dir: moves_dir(&profile()?, &move_id)?,
            session_id: session_id.clone(),
            move_id,
            title,
            known,
            include,
            arrived: previous.map(|kept| kept.renamed),
            abort: Abort::timeout(LONG),
        };
        let packed = build_package(&input).await?;
        leaving.kept.submodules = Some(
            packed
                .manifest
                .git
                .as_ref()
                .is_some_and(|git| git.submodules),
        );
        leaving.kept.mark.left = packed.left;
        write_mark(&cwd, &session_id, Some(leaving)).await?;
        Ok::<_, Error>(packed.manifest)
    }
    .await;
    match packed {
        Ok(manifest) => reply(json!({ "manifest": manifest })),
        Err(error) => {
            write_mark(&cwd, &session_id, restored).await?;
            Err(error)
        }
    }
}

async fn land_host(host: Arc<dyn MoveHost>) -> Result<LandHost> {
    Ok(LandHost {
        cwd: host.cwd(),
        profile: profile()?,
        sandboxes: sandboxes(&host).await?,
        host,
    })
}

async fn run(host: Arc<dyn MoveHost>, input: CommandInput) -> Result<Reply> {
    match input.kind() {
        "chat.move.look" => look(host, read(&input)?).await,
        "chat.move.commits" => commits(host, read(&input)?).await,
        "chat.move.known" => known(host, read(&input)?).await,
        "chat.move.pack" => {
            let pack_input: Pack = read(&input)?;
            moves_dir(Path::new(""), &pack_input.move_id)?;
            check(
                pack_input.known.len() <= 200 && pack_input.known.iter().all(|id| is_commit(id)),
                "known",
            )?;
            let include = &pack_input.include;
            check(
                include.len() <= 200 && include.iter().all(|path| !path.is_empty()),
                "include",
            )?;
            let key = format!("{}:{}", host.cwd().display(), pack_input.session_id);
            let work = Box::pin(pack(host, pack_input));
            CHATS.run(&key, "chat pack", work, &Abort::new()).await
        }
        "chat.move.land" => {
            let Land { mut manifest } = read(&input)?;
            manifest
                .validate("manifest")
                .map_err(|issue| Error::invalid(format!("{} {}", issue.path, issue.message)))?;
            let abort = Abort::timeout(SANDBOX_WAIT);
            let landed = land_package(land_host(host).await?, manifest, abort, None).await?;
            reply(json!({ "landed": landed }))
        }
        "chat.move.landed" => {
            let Landed { move_id, close } = read(&input)?;
            moves_dir(Path::new(""), &move_id)?;
            let abort = Abort::timeout(SANDBOX_WAIT);
            let landed = landed_move(land_host(host).await?, move_id, close, abort).await?;
            reply(json!({ "landed": landed }))
        }
        "chat.move.settle" => {
            let Settle {
                session_id,
                move_id,
                outcome,
                to,
            } = read(&input)?;
            assert_session_id(&session_id)?;
            moves_dir(Path::new(""), &move_id)?;
            let key = format!("{}:{session_id}", host.cwd().display());
            let settle_host = SettleHost {
                cwd: host.cwd(),
                profile: profile()?,
                sandboxes: sandboxes(&host).await?,
                host,
            };
            let outcome = match outcome {
                Outcome::Left => SettleOutcome::Left,
                Outcome::Stayed => SettleOutcome::Stayed,
            };
            let settle = SettleInput {
                session_id,
                move_id,
                outcome,
                to,
            };
            let work = settle_move(settle_host, settle);
            CHATS.run(&key, "chat settle", work, &Abort::new()).await?;
            reply(json!({}))
        }
        other => Err(Error::invalid(format!("unknown command: {other}"))),
    }
}
