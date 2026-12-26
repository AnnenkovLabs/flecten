//! The fields of the `chat.move.*` commands.

use fl_proto_services::moves::{MoveManifest, MovePeer};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Session {
    pub(crate) session_id: String,
}

#[derive(Deserialize)]
pub(crate) struct Known {
    pub(crate) commits: Vec<String>,
}

#[derive(Deserialize)]
pub(crate) struct To {
    #[serde(deserialize_with = "Option::deserialize")]
    pub(crate) location: Option<String>,
    pub(crate) name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Pack {
    pub(crate) session_id: String,
    pub(crate) move_id: String,
    pub(crate) known: Vec<String>,
    pub(crate) to: To,
    #[serde(default)]
    pub(crate) include: Vec<String>,
}

#[derive(Deserialize)]
pub(crate) struct Land {
    pub(crate) manifest: MoveManifest,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Landed {
    pub(crate) move_id: String,
    #[serde(default)]
    pub(crate) close: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Outcome {
    Left,
    Stayed,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Settle {
    pub(crate) session_id: String,
    pub(crate) move_id: String,
    pub(crate) outcome: Outcome,
    pub(crate) to: Option<MovePeer>,
}
