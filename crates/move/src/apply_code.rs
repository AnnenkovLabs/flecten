//! What came back from another folder, into this one.

use std::path::PathBuf;

use fl_base::{Abort, Result};
use fl_exec::sandbox::{apply_patch, locate_repo};
use fl_proto_services::chats::Code;

use crate::code::{repository, unbundle};
use crate::error::failed;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppliedCode {
    Applied { files: usize },
    NoChanges,
    Conflict { detail: String },
}

pub struct ApplyCode {
    pub folder: PathBuf,
    pub dir: PathBuf,
    pub code: Code,
    pub base: String,
    pub abort: Abort,
}

/// The difference between what travelled and what came back, into the working tree of `folder` as
/// uncommitted changes, whole or not at all.
pub async fn apply_code(input: &ApplyCode) -> Result<AppliedCode> {
    let ApplyCode {
        code, base, abort, ..
    } = input;
    let folder = repository(&input.folder, abort).await?;
    unbundle(&folder, &input.dir, code, abort).await?;
    // Settings of the person can color a patch, drop its prefixes or convert the files in it.
    let args = [
        "diff",
        "--binary",
        "--full-index",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        base,
        &code.work,
    ];
    let patch = folder.git.output(&args, None).await?;
    if !crate::git::succeeded(&patch) {
        return Err(failed(format!("git diff failed: {}", patch.stderr)));
    }
    if patch.stdout.is_empty() {
        return Ok(AppliedCode::NoChanges);
    }
    let names = folder
        .git
        .list(&[
            "diff",
            "--name-only",
            "-z",
            "--no-renames",
            base,
            &code.work,
        ])
        .await?;
    let repo = locate_repo(&folder.top).await?.repo;
    Ok(match apply_patch(&repo, patch.stdout).await? {
        Some(detail) => AppliedCode::Conflict { detail },
        None => AppliedCode::Applied { files: names.len() },
    })
}
