//! The package of a move: the chat, and the commits of its folder as they are.

use std::fs::{self, File};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

use fl_base::fs::{create_dir_durable, write_atomic_sync};
use fl_base::hash::hex;
use fl_base::paths::{canonical_path, relative_posix};
use fl_base::{Abort, Error, Result, env, task};
use fl_proto::Validate;
use fl_proto_services::moves::{
    MoveErrorCode, MoveFile, MoveFileName, MoveLeft, MoveManifest, MoveOrigin,
};
use sha2::{Digest, Sha256};

use crate::chat::pack_chat_bundle;
use crate::error::{failed, move_error};
use crate::folder_state::{Folder, find_repo, shadow_folder};
use crate::inspect::inspect_folder;
use crate::mark::Renamed;
use crate::pack_repo::pack_repository;

const MAX_PACKAGE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const MAX_KNOWN: usize = 200;

/// The refs of a move while its commits are packed or unpacked.
pub fn refs_of(move_id: &str) -> String {
    format!("refs/flecten/move/{move_id}")
}

/// What to pack.
#[derive(Clone, Debug)]
pub struct PackInput {
    /// Project folder of the chat; its state folder keeps the session.
    pub cwd: PathBuf,
    /// Folder the chat works in: `cwd` or its sandbox.
    pub folder: PathBuf,
    /// Package folder, made here.
    pub dir: PathBuf,
    pub session_id: String,
    pub move_id: String,
    pub title: String,
    pub known: Vec<String>,
    pub include: Vec<String>,
    /// Set for a chat that arrived here, with the name its branch had before: an empty folder has
    /// to say so to the one it came from.
    pub arrived: Option<Option<Renamed>>,
    pub abort: Abort,
}

#[derive(Clone, Debug)]
pub struct Packed {
    pub manifest: MoveManifest,
    /// The folder as it leaves; nothing when it holds nothing.
    pub left: Option<MoveLeft>,
}

/// Commits of `known` that this repository has with their whole history, newest first.
pub async fn known_commits(folder: &Folder, known: &[String]) -> Result<Vec<String>> {
    if known.is_empty() {
        return Ok(Vec::new());
    }
    // ponytail: a shallow clone claims nothing and gets the whole history; walk the boundaries if
    // moves into shallow clones become common.
    if folder
        .git
        .line(&["rev-parse", "--is-shallow-repository"])
        .await?
        == "true"
    {
        return Ok(Vec::new());
    }
    let input = format!("{}\n", known.join("\n")).into_bytes();
    let found = folder
        .git
        .feed(&["cat-file", "--batch-check"], Some(input))
        .await?;
    Ok(found
        .lines()
        .filter_map(|entry| {
            let mut fields = entry.split(' ');
            let id = fields.next()?;
            (fields.next() == Some("commit")).then(|| id.to_owned())
        })
        .take(MAX_KNOWN)
        .collect())
}

fn hash_file(path: &Path, abort: &Abort) -> Result<(u64, String)> {
    let failed = |error| Error::file("read", path, error);
    let mut file = File::open(path).map_err(failed)?;
    let mut hash = Sha256::new();
    let mut chunk = vec![0; 128 * 1024];
    let mut bytes = 0;
    loop {
        abort.check()?;
        match file.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => {
                hash.update(&chunk[..read]);
                bytes += read as u64;
            }
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) => return Err(failed(error)),
        }
    }
    Ok((bytes, hex(&hash.finalize())))
}

pub(crate) async fn describe_file(
    dir: &Path,
    name: MoveFileName,
    abort: &Abort,
) -> Result<MoveFile> {
    let path = dir.join(name.as_str());
    let abort = abort.clone();
    task::blocking(
        "package hash",
        Box::new(move || {
            let (bytes, sha256) = hash_file(&path, &abort)?;
            Ok(MoveFile {
                name,
                bytes,
                sha256,
            })
        }),
    )
    .await
}

async fn assemble(input: &PackInput) -> Result<Packed> {
    let PackInput {
        cwd, dir, abort, ..
    } = input;
    let scratch = dir.join("scratch");
    let (folder, empty) = match find_repo(&input.folder, abort).await? {
        Some(folder) => (folder, false),
        None => {
            let folder = shadow_folder(&input.folder, &scratch, abort).await?;
            let empty = inspect_folder(&folder).await? == 0 && input.arrived.is_none();
            (folder, empty)
        }
    };
    let project = match folder.own {
        true => find_repo(cwd, abort).await?,
        false => None,
    };
    let cwd_real = canonical_path(cwd)?;
    let prefix = project
        .and_then(|project| relative_posix(&project.top, &cwd_real))
        .unwrap_or_default();
    let code = match empty {
        true => None,
        false => Some(pack_repository(input, &folder, prefix).await?),
    };
    let chat = dir.join("chat.bundle");
    pack_chat_bundle(cwd, &input.session_id, &chat, &scratch, abort).await?;
    let mut files = vec![describe_file(dir, MoveFileName::Chat, abort).await?];
    if code.is_some() {
        files.push(describe_file(dir, MoveFileName::Code, abort).await?);
    }
    if files.iter().map(|file| file.bytes).sum::<u64>() > MAX_PACKAGE_BYTES {
        let message = "The chat and its files are larger than 2 GiB.";
        return Err(move_error(MoveErrorCode::TooLarge, message));
    }
    let (git, left) = code.unzip();
    let mut manifest = MoveManifest {
        version: 1,
        id: input.move_id.clone(),
        session_id: input.session_id.clone(),
        title: input.title.clone(),
        from: MoveOrigin {
            name: env::host_name(),
            cwd: canonical_path(&input.folder)?
                .to_string_lossy()
                .into_owned(),
        },
        files,
        git,
    };
    manifest
        .validate("")
        .map_err(|issue| failed(format!("{} {}", issue.path, issue.message)))?;
    let _ = fs::remove_dir_all(&scratch);
    let text = format!("{}\n", serde_json::to_string(&manifest)?);
    write_atomic_sync(&dir.join("manifest.json"), text.as_bytes(), Some(0o600))?;
    Ok(Packed { manifest, left })
}

/// Makes the package of a move in `input.dir`; a failed one leaves nothing.
pub async fn build_package(input: &PackInput) -> Result<Packed> {
    let _ = fs::remove_dir_all(&input.dir);
    create_dir_durable(&input.dir, Some(0o700))?;
    let packed = assemble(input).await;
    if packed.is_err() {
        let _ = fs::remove_dir_all(&input.dir);
    }
    packed
}
