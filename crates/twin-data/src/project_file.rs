//! `twin.json`: what one project decided.

use fl_base::{Error, Result, utf16};
use fl_proto::Validate;
use fl_proto::model_choice::ModelChoice;
use fl_proto_services::twin::{
    TwinCandidate, TwinEntry, TwinSourceId, TwinTraining, TwinTrainingState,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::library::TwinLibraryContent;
use crate::state::TwinState;

/// `twin.json`.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct ProjectFile {
    pub version: u8,
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub training_model: Option<ModelChoice>,
    pub source_ids: Vec<TwinSourceId>,
    pub candidates: Vec<TwinCandidate>,
    pub training: TwinTraining,
}

/// Version 2 kept the persona inside the project.
#[derive(Deserialize)]
struct LegacyLibrary {
    entries: Vec<TwinEntry>,
    processed: Vec<String>,
}

pub(crate) fn invalid(what: impl std::fmt::Display) -> Error {
    Error::invalid(what.to_string())
}

impl ProjectFile {
    pub fn checked(mut self) -> Result<Self> {
        self.training.samples = None;
        self.training.trace = None;
        if self.source_ids.len() > 12 || self.candidates.len() > 100 {
            return Err(invalid("too many sources or candidates"));
        }
        self.training_model
            .validate("trainingModel")
            .map_err(invalid)?;
        self.candidates.validate("candidates").map_err(invalid)?;
        self.training.validate("training").map_err(invalid)?;
        Ok(self)
    }

    pub fn into_state(self, content: TwinLibraryContent) -> TwinState {
        TwinState {
            enabled: self.enabled,
            training_model: self.training_model,
            source_ids: self.source_ids,
            candidates: self.candidates,
            training: settled(self.training),
            entries: content.entries,
            processed: content.processed,
        }
    }
}

/// A run cannot outlive its process, and an old error is not news.
fn settled(mut training: TwinTraining) -> TwinTraining {
    use TwinTrainingState::*;
    match training.state {
        Error => {
            training.state = Idle;
            training.message.clear();
        }
        Reading | Learning => {
            training.state = Cancelled;
            training.message =
                "Learning was interrupted. Start a new import to continue.".to_owned();
        }
        Idle | Ready | Cancelled => {}
    }
    training
}

/// A stored project file, with the entries of an old one.
pub(crate) fn parse(mut value: Value) -> Result<(ProjectFile, Option<Vec<TwinEntry>>)> {
    let mut legacy = None;
    if value["version"] == 2 {
        let object = value
            .as_object_mut()
            .ok_or_else(|| invalid("not an object"))?;
        let mut library = serde_json::Map::new();
        for key in ["entries", "processed"] {
            library.extend(object.remove_entry(key));
        }
        let mut library: LegacyLibrary =
            fl_base::json::from_value(library.into()).map_err(invalid)?;
        library.entries.validate("entries").map_err(invalid)?;
        if library.entries.len() > 200
            || library.processed.len() > 50_000
            || library.processed.iter().any(|d| utf16::len(d) > 64)
        {
            return Err(invalid("too many entries"));
        }
        legacy = Some(library.entries);
    } else if value["version"] != 3 {
        return Err(invalid("unknown version"));
    }
    let project: ProjectFile = fl_base::json::from_value(value).map_err(invalid)?;
    Ok((project.checked()?, legacy))
}
