//! What a land is about to change, written before it does, so that it can be taken back.

use std::path::{Path, PathBuf};

use fl_proto_services::moves::MovePlace;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Head {
    pub r#ref: Option<String>,
    pub commit: Option<String>,
}

/// The plan of one land.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Journal {
    pub place: MovePlace,
    /// Project folder that keeps the chat: a folder inside, or next to, the one asked.
    pub cwd: PathBuf,
    /// The land made `cwd` next to the asked folder, so taking it back removes it.
    pub made: bool,
    pub folder: PathBuf,
    pub sandbox: Option<String>,
    /// Branch that gets `tip`, and where it was before; none when HEAD is detached.
    pub branch: Option<String>,
    pub branch_before: Option<String>,
    pub head: Option<Head>,
    /// Trees of the folder before and after; none when no file is written.
    pub before: Option<String>,
    pub work: Option<String>,
    pub tip: Option<String>,
    pub index_before: Option<String>,
}

impl Journal {
    pub(crate) fn untouched(place: MovePlace, folder: &Path, cwd: &Path) -> Self {
        Self {
            place,
            cwd: cwd.to_owned(),
            made: false,
            folder: folder.to_owned(),
            sandbox: None,
            branch: None,
            branch_before: None,
            head: None,
            before: None,
            work: None,
            tip: None,
            index_before: None,
        }
    }
}
