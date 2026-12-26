//! The checkpoints of one workspace on disk.

mod capture;

use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use fl_base::paths::{canonical_path, project_paths, resolve, resolve_from};
use fl_base::strings::locale_compare;
use fl_base::{Abort, BoxFuture, Error, KeyedSerializer, Result, task, time};
use fl_ports::codes::checkpoint as codes;
use fl_ports::{
    Checkpoint, CheckpointCapture, CheckpointDiff, CheckpointGap, CheckpointTarget, Checkpoints,
    FileImages, RestoreOptions, RestoreResult,
};

use crate::objects::{ObjectStore, files_in, hashes_of, remove_if_there};
use crate::{manifest, restore};

/// Capture and prune of every store with the same folder take turns: a sweep must not remove an
/// object whose manifest is not written yet.
static TURNS: LazyLock<KeyedSerializer> = LazyLock::new(KeyedSerializer::new);

/// Which checkpoints `prune` drops; one of the two limits is needed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PruneOptions {
    /// How many of the newest stay.
    pub keep: Option<u64>,
    /// Checkpoints at least this old go.
    pub max_age_ms: Option<u64>,
}

/// What `prune` removed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PruneResult {
    pub removed: Vec<String>,
    pub objects_removed: u64,
    pub bytes_freed: u64,
}

/// Says whether it is still wanted.
type Listener = Box<dyn Fn() -> bool + Send + Sync>;

struct Inner {
    root: PathBuf,
    cwd: PathBuf,
    objects: ObjectStore,
    manifests: PathBuf,
    listeners: Mutex<Vec<Listener>>,
}

/// Checkpoints below `<state>/checkpoints`. Clones share one store.
#[derive(Clone)]
pub struct CheckpointStore(Arc<Inner>);

impl CheckpointStore {
    /// The store of the workspace `cwd`, in its state folder unless `root` names another.
    pub fn new(cwd: &Path, root: Option<&Path>) -> Self {
        let cwd = resolve(cwd);
        let root = match root {
            Some(root) => resolve_from(&cwd, root),
            None => resolve_from(&cwd, &project_paths(&cwd).flecten.join("checkpoints")),
        };
        Self(Arc::new(Inner {
            objects: ObjectStore::new(root.join("objects")),
            manifests: root.join("manifests"),
            listeners: Mutex::new(Vec::new()),
            root,
            cwd,
        }))
    }

    /// The folder of the store.
    pub fn root(&self) -> &Path {
        &self.0.root
    }

    /// The workspace.
    pub fn cwd(&self) -> &Path {
        &self.0.cwd
    }

    /// Calls `listener` after each change of the store or of the workspace through it, for as long
    /// as it answers true.
    pub fn on_mutate(&self, listener: Box<dyn Fn() -> bool + Send + Sync>) {
        self.listeners().push(listener);
    }

    /// Makes the folders of the store.
    pub fn init(&self) -> BoxFuture<'static, Result<()>> {
        let store = self.clone();
        task::blocking("init checkpoints", Box::new(move || store.create_folders()))
    }

    /// One checkpoint.
    pub fn get(&self, id: &str) -> BoxFuture<'static, Result<Checkpoint>> {
        let (store, id) = (self.clone(), id.to_owned());
        task::blocking("read checkpoint", Box::new(move || store.read(&id)))
    }

    /// Drops old checkpoints and the objects that no kept one refers to.
    pub fn prune(
        &self,
        options: PruneOptions,
        signal: Abort,
    ) -> BoxFuture<'static, Result<PruneResult>> {
        if options.keep.is_none() && options.max_age_ms.is_none() {
            let error = Error::new(codes::INVALID_OPTIONS, "prune requires keep or maxAgeMs");
            return Box::pin(std::future::ready(Err(error)));
        }
        let (store, stop) = (self.clone(), signal.clone());
        self.in_turn(&signal, move || store.prune_now(options, &stop))
    }

    fn listeners(&self) -> std::sync::MutexGuard<'_, Vec<Listener>> {
        self.0
            .listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn mutated(&self) {
        self.listeners().retain(|listener| listener());
    }

    /// Blocking work that waits for its turn. A stopped signal ends the waiting at once.
    fn in_turn<T: Send + 'static>(
        &self,
        signal: &Abort,
        work: impl FnOnce() -> Result<T> + Send + 'static,
    ) -> BoxFuture<'static, Result<T>> {
        let key = canonical_path(&self.0.root)
            .unwrap_or_else(|_| self.0.root.clone())
            .to_string_lossy()
            .into_owned();
        let work = Box::pin(async move { task::blocking("checkpoint", Box::new(work)).await });
        TURNS.run(&key, "checkpoint", work, signal)
    }

    fn create_folders(&self) -> Result<()> {
        for dir in [self.0.objects.dir(), &self.0.manifests] {
            std::fs::create_dir_all(dir).map_err(|error| Error::file("create", dir, error))?;
        }
        Ok(())
    }

    fn read(&self, id: &str) -> Result<Checkpoint> {
        manifest::read(&self.0.manifests, id)
    }

    /// Newest first. A broken or vanishing manifest does not hide the others.
    fn read_all(&self) -> Result<Vec<Checkpoint>> {
        let mut all: Vec<Checkpoint> = files_in(&self.0.manifests)?
            .iter()
            .filter_map(|(name, _)| self.read(name.strip_suffix(".json")?).ok())
            .collect();
        all.sort_by(|left, right| {
            locale_compare(&right.created_at, &left.created_at)
                .then_with(|| locale_compare(&right.id, &left.id))
        });
        Ok(all)
    }

    fn prune_now(&self, options: PruneOptions, signal: &Abort) -> Result<PruneResult> {
        let now = time::now_ms();
        let mut result = PruneResult::default();
        let mut kept = Vec::new();
        for (index, checkpoint) in self.read_all()?.into_iter().enumerate() {
            signal.check()?;
            let too_old = options.max_age_ms.is_some_and(|age| {
                time::parse_iso(&checkpoint.created_at)
                    .is_some_and(|at| i128::from(now - at) >= i128::from(age))
            });
            if too_old || options.keep.is_some_and(|keep| index as u64 >= keep) {
                let path = self.0.manifests.join(format!("{}.json", checkpoint.id));
                remove_if_there(&path)?;
                result.removed.push(checkpoint.id);
            } else {
                kept.push(checkpoint);
            }
        }
        let referenced = kept
            .iter()
            .flat_map(|checkpoint| hashes_of(&checkpoint.files))
            .collect();
        (result.objects_removed, result.bytes_freed) = self.0.objects.sweep(&referenced, signal)?;
        Ok(result)
    }
}

impl Checkpoints for CheckpointStore {
    fn capture(
        &self,
        capture: CheckpointCapture,
        signal: Abort,
    ) -> BoxFuture<'_, Result<Checkpoint>> {
        let (store, stop) = (self.clone(), signal.clone());
        self.in_turn(&signal, move || store.capture_now(capture, &stop))
    }

    fn record_after<'a>(
        &'a self,
        id: &'a str,
        after: Option<FileImages>,
        gap: Option<CheckpointGap>,
        signal: Abort,
    ) -> BoxFuture<'a, Result<Checkpoint>> {
        let (store, stop, id) = (self.clone(), signal.clone(), id.to_owned());
        self.in_turn(&signal, move || {
            store.record_after_now(&id, after, gap, &stop)
        })
    }

    fn list(&self) -> BoxFuture<'_, Result<Vec<Checkpoint>>> {
        let store = self.clone();
        task::blocking("list checkpoints", Box::new(move || store.read_all()))
    }

    fn find<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<Checkpoint>> {
        self.get(id)
    }

    fn workspace(&self) -> Option<&Path> {
        Some(self.cwd())
    }

    fn diff<'a>(&'a self, id: &'a str, signal: Abort) -> BoxFuture<'a, Result<CheckpointDiff>> {
        let (store, id) = (self.clone(), id.to_owned());
        task::blocking(
            "diff checkpoint",
            Box::new(move || store.diff_now(&id, &signal)),
        )
    }

    fn restore<'a>(
        &'a self,
        id: &'a str,
        target: CheckpointTarget,
        options: RestoreOptions,
        signal: Abort,
    ) -> BoxFuture<'a, Result<RestoreResult>> {
        let (store, id) = (self.clone(), id.to_owned());
        task::blocking(
            "restore checkpoint",
            Box::new(move || {
                let manifest = store.read(&id)?;
                let expected = options.expected_session_id.as_ref();
                if expected.is_some() && manifest.session_id.as_ref() != expected {
                    return Err(Error::new(
                        codes::INVALID_OPTIONS,
                        "Checkpoint does not belong to this task",
                    ));
                }
                let needs_after = target == CheckpointTarget::After || expected.is_some();
                if needs_after && manifest.finalized_at.is_none() {
                    return Err(Error::new(
                        codes::NOT_FINALIZED,
                        format!("Checkpoint {id} has no after state"),
                    ));
                }
                let inner = &store.0;
                let result = restore::restore(
                    &manifest,
                    target,
                    &inner.cwd,
                    &inner.objects,
                    &options,
                    &signal,
                );
                // A restore that fails halfway has changed files too.
                store.mutated();
                result
            }),
        )
    }
}
