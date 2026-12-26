//! Switches, sources and training status belong to the project; cases belong to the person.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use fl_base::fs::{read_bounded, write_atomic_sync};
use fl_base::paths::project_paths;
use fl_base::{Abort, BoxFuture, Error, Result, codes, task};
use fl_proto::model_choice::ModelChoice;
use fl_proto_services::twin::{
    TwinCandidate, TwinEntry, TwinSourceId, TwinTraining, TwinTrainingState, TwinUsage,
};
use serde_json::Value;

use crate::library::{TwinLibrary, twin_home};
use crate::merge::merge_saved;
use crate::project_file::{ProjectFile, invalid, parse};

/// What this project decided, together with the cases every project shares.
#[derive(Debug, Clone, PartialEq)]
pub struct TwinState {
    pub enabled: bool,
    pub training_model: Option<ModelChoice>,
    pub source_ids: Vec<TwinSourceId>,
    pub candidates: Vec<TwinCandidate>,
    pub training: TwinTraining,
    pub entries: Vec<TwinEntry>,
    pub processed: Vec<String>,
}

/// Training that never ran.
pub fn idle_training() -> TwinTraining {
    TwinTraining {
        state: TwinTrainingState::Idle,
        message: String::new(),
        sessions: 0,
        messages: 0,
        usage: TwinUsage::default(),
        provider: String::new(),
        model: String::new(),
        samples: None,
        trace: None,
    }
}

/// A project that has not used Twin.
pub fn empty_twin_state() -> TwinState {
    TwinState {
        enabled: false,
        training_model: None,
        source_ids: Vec::new(),
        candidates: Vec::new(),
        training: idle_training(),
        entries: Vec::new(),
        processed: Vec::new(),
    }
}

struct Project {
    path: PathBuf,
    /// The text last written, so an unchanged project is not written again.
    written: Mutex<String>,
    saving: Mutex<()>,
}

/// Reads and saves the state of one project.
#[derive(Clone)]
pub struct TwinStateStore {
    pub library: TwinLibrary,
    project: Arc<Project>,
}

impl TwinStateStore {
    /// The store of the project in `cwd`; `home` replaces the profile of the user.
    pub fn new(cwd: &Path, home: Option<&Path>) -> Self {
        Self {
            library: TwinLibrary::new(&twin_home(home)),
            project: Arc::new(Project {
                path: project_paths(cwd).flecten.join("twin.json"),
                written: Mutex::default(),
                saving: Mutex::default(),
            }),
        }
    }

    fn read_project(&self) -> Result<Option<Value>> {
        let path = &self.project.path;
        match fs::metadata(path) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(Error::file("read", path, error)),
            Ok(info) if !info.is_file() || info.len() > 4 * 1024 * 1024 => {
                return Err(Error::new(
                    codes::TOO_LARGE,
                    "Twin state exceeds its storage boundary",
                ));
            }
            Ok(_) => {}
        }
        fl_base::json::from_slice(&read_bounded(path, 4 * 1024 * 1024)?)
            .map(Some)
            .map_err(invalid)
    }

    fn write_project(&self, state: &TwinState, abort: &Abort) -> Result<()> {
        let file = ProjectFile {
            version: 3,
            enabled: state.enabled,
            training_model: state.training_model.clone(),
            source_ids: state.source_ids.clone(),
            candidates: state.candidates.clone(),
            training: state.training.clone(),
        }
        .checked()?;
        let mut text = serde_json::to_string(&file).map_err(invalid)?;
        text.push('\n');
        let mut written = self
            .project
            .written
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if text == *written {
            return Ok(());
        }
        abort.check()?;
        write_atomic_sync(&self.project.path, text.as_bytes(), Some(0o600))?;
        *written = text;
        Ok(())
    }

    fn load_now(&self) -> Result<TwinState> {
        let Some(value) = self.read_project()? else {
            let content = self.library.read_now()?;
            return Ok(TwinState {
                entries: content.entries,
                processed: content.processed,
                ..empty_twin_state()
            });
        };
        let (project, legacy) = parse(value)?;
        let Some(entries) = legacy else {
            return Ok(project.into_state(self.library.read_now()?));
        };
        let path = &self.project.path;
        let mut backup = path.clone().into_os_string();
        backup.push(".v2.bak");
        fs::copy(path, backup).map_err(|error| Error::file("copy", path, error))?;
        // Old hashes are dropped on purpose: the same history is read again, now with the work in it.
        let content = self.library.update_now(
            Box::new(move |mut current| {
                let known: Vec<String> = current
                    .entries
                    .iter()
                    .map(|entry| entry.candidate.id.clone())
                    .collect();
                current.entries.extend(
                    entries
                        .into_iter()
                        .filter(|entry| !known.contains(&entry.candidate.id)),
                );
                Ok(current)
            }),
            &Abort::new(),
        )?;
        let state = project.into_state(content);
        self.write_project(&state, &Abort::new())?;
        Ok(state)
    }

    fn save_now(&self, previous: TwinState, next: TwinState, abort: &Abort) -> Result<TwinState> {
        let _saving = self
            .project
            .saving
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        self.write_project(&next, abort)?;
        if previous.entries == next.entries && previous.processed == next.processed {
            return Ok(next);
        }
        let (before, after) = (previous.clone(), next.clone());
        let change = Box::new(move |current| merge_saved(current, &before, &after));
        match self.library.update_now(change, abort) {
            Ok(content) => Ok(TwinState {
                entries: content.entries,
                processed: content.processed,
                ..next
            }),
            Err(error) => {
                // The project must not claim to have learned what the library never took.
                let _ = self.write_project(&previous, &Abort::new());
                Err(error)
            }
        }
    }

    /// The state of the project with the shared cases.
    pub fn load(&self) -> BoxFuture<'static, Result<TwinState>> {
        let store = self.clone();
        task::blocking(
            "load twin state",
            Box::new(move || {
                store.load_now().map_err(|error| {
                    Error::new(
                        error.code,
                        format!(
                            "Twin state is unavailable; the original file was preserved: {error}"
                        ),
                    )
                })
            }),
        )
    }

    /// Saves what changed from `previous` to `next` and returns the merged state.
    pub fn save(
        &self,
        previous: TwinState,
        next: TwinState,
        abort: Abort,
    ) -> BoxFuture<'static, Result<TwinState>> {
        let store = self.clone();
        task::blocking(
            "save twin state",
            Box::new(move || store.save_now(previous, next, &abort)),
        )
    }
}
