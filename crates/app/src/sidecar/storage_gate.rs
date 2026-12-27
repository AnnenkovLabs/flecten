//! Keeps the project closed until its old storage was moved and the user accepted the result.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_base::paths::{canonical_existing_path, canonical_path, home_dir, read_project_index};
use fl_base::redact::redact;
use fl_base::{Abort, Error, Result, env, task};
use fl_proto::storage_migration::{
    MigrationPhase, MigrationStep, StorageMigrationDamage, StorageMigrationState,
};
use fl_store::storage_migration::{
    accept_storage_migration, damaged_storage_record, inspect_storage_migration,
    interrupted_storage_migration, migrate_storage_roots, repair_storage_records,
};
use indexmap::IndexSet;
use serde_json::{Map, Value, json};

use super::output::Output;
use crate::profile::{SCRATCH_DIR, profile};

/// Commands about the storage, which also work before the project is open.
pub(super) const STORAGE_COMMANDS: [&str; 4] = [
    "storage.migrate",
    "storage.accept",
    "storage.status",
    "storage.repair",
];

/// The folder of a remembered project. One that is offline or closed to this person waits until it is
/// opened; any other failure could hide storage that has to move.
fn remembered_root(path: &Path) -> Result<Option<PathBuf>> {
    use std::io::ErrorKind::{NotADirectory, NotFound, PermissionDenied};
    match std::fs::metadata(path) {
        Ok(found) if !found.is_dir() => Ok(None),
        Ok(_) => canonical_existing_path(path).map(Some),
        Err(error) if matches!(error.kind(), NotFound | NotADirectory | PermissionDenied) => {
            Ok(None)
        }
        Err(error) => Err(Error::file("read", path, error)),
    }
}

/// The folders whose storage this process may touch.
#[derive(Default)]
struct Roots {
    /// The open project and the profile: nothing works without them.
    own: Vec<PathBuf>,
    /// The other projects. One that fails waits until it is opened itself.
    others: Vec<PathBuf>,
}

impl Roots {
    fn all(&self) -> Vec<PathBuf> {
        [self.own.as_slice(), &self.others].concat()
    }
}

fn storage_roots(cwd: &Path) -> Result<Roots> {
    let mut roots = IndexSet::from([canonical_existing_path(cwd)?]);
    let mut others = IndexSet::new();
    if env::product("CONFIG").is_some_and(|path| !path.trim().is_empty()) {
        return Ok(Roots {
            own: roots.into_iter().collect(),
            ..Roots::default()
        });
    }
    if let Some(profile) = profile() {
        roots.insert(profile.clone());
        roots.insert(profile.join(SCRATCH_DIR));
        for project in read_project_index(&profile)?.projects {
            others.extend(remembered_root(&project.path)?);
        }
    } else {
        roots.insert(home_dir());
    }
    let canonical = |roots: IndexSet<PathBuf>| -> Result<IndexSet<PathBuf>> {
        roots.iter().map(|root| canonical_path(root)).collect()
    };
    let (own, others) = (canonical(roots)?, canonical(others)?);
    Ok(Roots {
        others: others.difference(&own).cloned().collect(),
        own: own.into_iter().collect(),
    })
}

struct Gate {
    state: Option<StorageMigrationState>,
    roots: Vec<PathBuf>,
    running: bool,
}

/// The state of the move of old storage.
pub(super) struct StorageGate {
    cwd: PathBuf,
    output: Arc<Output>,
    gate: Mutex<Gate>,
    /// Stops when the project may open.
    accepted: Abort,
}

fn texts(paths: &[PathBuf]) -> Vec<String> {
    let text = |path: &PathBuf| path.to_string_lossy().into_owned();
    paths.iter().map(text).collect()
}

impl StorageGate {
    pub fn new(cwd: &Path, output: Arc<Output>) -> Arc<Self> {
        Arc::new(Self {
            cwd: cwd.to_owned(),
            output,
            gate: Mutex::new(Gate {
                state: None,
                roots: Vec::new(),
                running: false,
            }),
            accepted: Abort::new(),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Gate> {
        self.gate.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn is_blocked(&self) -> bool {
        !self.accepted.is_aborted()
    }

    /// Resolves once the project may open.
    pub async fn opened(&self) {
        self.accepted.cancelled().await;
    }

    fn emit(&self, state: &StorageMigrationState) {
        let message = json!({ "type": "storage.migration", "migration": state });
        self.output.local(&message);
    }

    fn publish(&self, change: impl FnOnce(&mut StorageMigrationState)) {
        let mut gate = self.lock();
        let Gate { state, roots, .. } = &mut *gate;
        let state = state.get_or_insert_with(|| StorageMigrationState {
            version: 1,
            phase: MigrationPhase::Required,
            step: MigrationStep::Inspect,
            completed: 0,
            total: roots.len() as u64,
            paths: texts(roots),
            current_path: None,
            backups: Vec::new(),
            error: None,
            damaged: None,
        });
        change(state);
        self.emit(state);
    }

    async fn failed(&self, error: &Error) {
        let message = error.to_string();
        let roots = self.lock().roots.clone();
        let damaged = damaged_storage_record(&roots).await.ok().flatten();
        self.publish(|state| {
            state.damaged = damaged.map(|record| StorageMigrationDamage {
                path: record.path.to_string_lossy().into_owned(),
                can_repair: record.can_repair,
            });
            state.phase = MigrationPhase::Failed;
            state.error = Some(redact(&message).into_owned());
        });
    }

    async fn read_roots(&self) -> Result<Roots> {
        let cwd = self.cwd.clone();
        let found = task::blocking("storage roots", Box::new(move || storage_roots(&cwd))).await?;
        let mut others = Vec::new();
        for other in found.others {
            if inspect_storage_migration(std::slice::from_ref(&other))
                .await
                .is_ok()
            {
                others.push(other);
            }
        }
        let roots = Roots { others, ..found };
        self.lock().roots = roots.all();
        Ok(roots)
    }

    /// Looks whether the storage has to move. A move that was cut off goes on by itself.
    pub async fn initialize(self: &Arc<Self>) {
        let look = async {
            let roots = self.read_roots().await?.all();
            if !inspect_storage_migration(&roots).await? {
                self.accepted.cancel();
                return Ok(());
            }
            self.publish(|state| state.phase = MigrationPhase::Required);
            if interrupted_storage_migration(&roots).await? {
                self.start();
            }
            Ok(())
        };
        if let Err(error) = look.await {
            self.failed(&error).await;
        }
    }

    /// Runs a command about the storage. Any other one has to wait for the move.
    pub async fn command(self: &Arc<Self>, name: &str) -> Result<Map<String, Value>> {
        match name {
            "storage.status" | "hello" | "status" => {
                let gate = self.lock();
                let state = gate.state.as_ref().filter(|_| self.is_blocked());
                if let Some(state) = state {
                    self.emit(state);
                }
                Ok(Map::from_iter([("migration".to_owned(), json!(state))]))
            }
            "storage.migrate" => {
                self.start();
                Ok(Map::new())
            }
            "storage.repair" => {
                self.repair().await?;
                Ok(Map::new())
            }
            "storage.accept" => {
                self.accept().await?;
                Ok(Map::new())
            }
            _ => Err(Error::invalid(
                "Complete storage migration before opening the core.",
            )),
        }
    }

    /// The person asked to set the damaged record aside; then the move goes on.
    async fn repair(self: &Arc<Self>) -> Result<()> {
        let roots = {
            let gate = self.lock();
            let phase = gate.state.as_ref().map(|state| state.phase);
            if phase != Some(MigrationPhase::Failed) {
                return Err(Error::invalid("Storage migration has nothing to repair."));
            }
            gate.roots.clone()
        };
        repair_storage_records(&roots).await?;
        self.start();
        Ok(())
    }

    async fn accept(&self) -> Result<()> {
        if !self.is_blocked() {
            return Ok(());
        }
        let roots = {
            let gate = self.lock();
            let phase = gate.state.as_ref().map(|state| state.phase);
            if phase != Some(MigrationPhase::Complete) {
                return Err(Error::invalid("Storage migration has not completed."));
            }
            gate.roots.clone()
        };
        let accepted = accept_storage_migration(&roots).await;
        match &accepted {
            Ok(()) => self.accepted.cancel(),
            Err(error) => self.failed(error).await,
        }
        accepted
    }

    fn start(self: &Arc<Self>) {
        {
            let mut gate = self.lock();
            let phase = gate.state.as_ref().map(|state| state.phase);
            let is_complete = phase == Some(MigrationPhase::Complete);
            if !self.is_blocked() || gate.running || is_complete {
                return;
            }
            gate.running = true;
        }
        self.publish(|state| {
            state.phase = MigrationPhase::Running;
            state.step = MigrationStep::Inspect;
            state.completed = 0;
            state.error = None;
            state.damaged = None;
        });
        let gate = self.clone();
        let work = async move {
            let moved = gate.migrate().await;
            gate.lock().running = false;
            if let Err(error) = moved {
                gate.failed(&error).await;
            }
        };
        task::spawn("storage migration", Box::pin(work));
    }

    async fn migrate(self: &Arc<Self>) -> Result<()> {
        let found = self.read_roots().await?;
        let roots = found.all();
        let progress = || {
            let (gate, roots) = (self.clone(), roots.clone());
            move |step: MigrationStep, root: &Path, backups: &[PathBuf]| {
                let done = roots.iter().position(|other| other == root);
                gate.publish(|state| {
                    state.phase = MigrationPhase::Running;
                    state.step = step;
                    state.current_path = Some(root.to_string_lossy().into_owned());
                    state.paths = texts(&roots);
                    state.total = roots.len() as u64;
                    state.completed = done.unwrap_or_default() as u64;
                    for backup in texts(backups) {
                        if !state.backups.contains(&backup) {
                            state.backups.push(backup);
                        }
                    }
                });
            }
        };
        migrate_storage_roots(&found.own, Box::new(progress())).await?;
        let mut moved = found.own;
        for other in found.others {
            let root = std::slice::from_ref(&other);
            if migrate_storage_roots(root, Box::new(progress()))
                .await
                .is_ok()
            {
                moved.push(other);
            }
        }
        self.lock().roots.clone_from(&moved);
        self.publish(|state| {
            state.phase = MigrationPhase::Complete;
            state.completed = moved.len() as u64;
            state.total = moved.len() as u64;
            state.paths = texts(&moved);
            state.current_path = None;
        });
        Ok(())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn only_a_remembered_project_that_is_away_is_passed_over() {
        let dir = fl_base::testing::temp_dir();
        assert_eq!(remembered_root(&dir.join("gone")).unwrap(), None);
        let looped = dir.join("looped");
        std::os::unix::fs::symlink(&looped, &looped).unwrap();
        assert!(remembered_root(&looped).is_err());
    }
}
