//! What this computer remembers of a move it received: `moves/<id>.json` in the project.

use std::path::{Path, PathBuf};

use fl_base::fs::{read_optional, write_atomic_sync};
use fl_base::paths::project_paths;
use fl_base::{Error, Result, json, time};
use fl_proto::Validate;
use fl_proto_services::moves::{MoveLanded, MoveManifest, move_id};
use serde::{Deserialize, Serialize};

use crate::journal::Journal;

const MAX_RECEIPT: u64 = 16 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Pending {
    pub manifest: MoveManifest,
    pub journal: Journal,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Receipt {
    /// This computer gave up on the move: it never lands here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub landed: Option<MoveLanded>,
    /// A land under way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<Pending>,
}

fn receipt_path(cwd: &Path, id: &str) -> Result<PathBuf> {
    move_id(id, "", "moveId")
        .map_err(|issue| Error::invalid(format!("moveId: {}", issue.message)))?;
    Ok(project_paths(cwd)
        .flecten
        .join("moves")
        .join(format!("{id}.json")))
}

pub(crate) fn read_receipt(cwd: &Path, id: &str) -> Result<Receipt> {
    let Some(bytes) = read_optional(&receipt_path(cwd, id)?, MAX_RECEIPT)? else {
        return Ok(Receipt::default());
    };
    let mut receipt: Receipt = json::parse_as(&String::from_utf8_lossy(&bytes))?;
    if let Some(pending) = &mut receipt.pending {
        pending
            .manifest
            .validate("pending.manifest")
            .map_err(|issue| Error::invalid(format!("{} {}", issue.path, issue.message)))?;
    }
    Ok(receipt)
}

pub(crate) fn write_receipt(cwd: &Path, id: &str, receipt: &Receipt) -> Result<()> {
    let text = format!("{}\n", serde_json::to_string(receipt)?);
    write_atomic_sync(&receipt_path(cwd, id)?, text.as_bytes(), Some(0o600))
}

pub(crate) fn landed_of(id: &str, session_id: &str, journal: &Journal) -> MoveLanded {
    MoveLanded {
        id: id.to_owned(),
        session_id: session_id.to_owned(),
        cwd: journal.cwd.to_string_lossy().into_owned(),
        folder: journal.folder.to_string_lossy().into_owned(),
        branch: journal.branch.clone(),
        place: journal.place,
        at: time::now_iso(),
    }
}
