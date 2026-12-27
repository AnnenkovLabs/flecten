//! The checkpoints of one workspace on disk.

mod capture;

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::{Duration, UNIX_EPOCH};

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

/// More saves of the person than this during one command are forgotten, the oldest first.
const MAX_SAVED: usize = 1000;

/// Which checkpoints `prune` drops; one of the limits is needed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PruneOptions {
    /// How many of the newest stay.
    pub keep: Option<u64>,
    /// Checkpoints at least this old go.
    pub max_age_ms: Option<u64>,
    /// How much the contents of the kept ones may take. The newest stays whatever it takes.
    pub max_bytes: Option<u64>,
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
    /// What the person saved in the editor, and when.
    saved: Mutex<VecDeque<(i64, String, String)>>,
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
            saved: Mutex::default(),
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

    /// Remembers that the person saved `path`, so that no command under way takes it for its own.
    pub fn note_saved(&self, path: &str, hash: &str) {
        let mut saved = self.saved();
        if saved.len() == MAX_SAVED {
            saved.pop_front();
        }
        saved.push_back((time::now_ms(), path.to_owned(), hash.to_owned()));
    }

    fn saved(&self) -> std::sync::MutexGuard<'_, VecDeque<(i64, String, String)>> {
        self.0.saved.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The files that other checkpoints and the person wrote since `started`, with the hash of what
    /// they left; none for a deleted file. What ended in the very millisecond of `started` was there
    /// before: the command before this one often ends right then.
    pub(crate) fn written_since(&self, started: i64) -> HashMap<String, Option<String>> {
        let mut found = HashMap::new();
        let since = |at: &Option<String>| {
            at.as_deref()
                .and_then(time::parse_iso)
                .is_some_and(|at| at > started)
        };
        // Only the manifests that are new enough are read. The clock of a file system lags a little.
        let from = UNIX_EPOCH + Duration::from_millis(started.max(1000) as u64 - 1000);
        let is_recent = |path: &Path| {
            let written = std::fs::metadata(path).and_then(|info| info.modified());
            written.is_ok_and(|at| at >= from)
        };
        let all = files_in(&self.0.manifests).unwrap_or_default();
        let mut recent: Vec<Checkpoint> = all
            .iter()
            .filter(|(_, path)| is_recent(path))
            .filter_map(|(name, _)| self.read(name.strip_suffix(".json")?).ok())
            .filter(|checkpoint| since(&checkpoint.finalized_at))
            .collect();
        recent.sort_by(|left, right| left.finalized_at.cmp(&right.finalized_at));
        for checkpoint in recent {
            let files = checkpoint.files.into_iter();
            found.extend(files.map(|file| (file.path, file.after_hash)));
        }
        let saved = self.saved();
        let saved = saved.iter().filter(|(at, ..)| *at > started);
        found.extend(saved.map(|(_, path, hash)| (path.clone(), Some(hash.clone()))));
        found
    }

    /// Keeps the later edits that a forced restore is about to overwrite, as a checkpoint of its own.
    fn keep_overwritten(
        &self,
        manifest: &Checkpoint,
        target: CheckpointTarget,
        options: &RestoreOptions,
        signal: &Abort,
    ) -> Result<Option<String>> {
        let paths = restore::conflicts(manifest, target, self.cwd(), options)?;
        if paths.is_empty() {
            return Ok(None);
        }
        let capture = CheckpointCapture {
            paths,
            label: format!("Before rollback: {}", manifest.label),
            tool: "restore".to_owned(),
            session_id: manifest.session_id.clone(),
            ..CheckpointCapture::default()
        };
        self.capture_now(capture, signal).map(|made| Some(made.id))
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
        let limits = [options.keep, options.max_age_ms, options.max_bytes];
        if limits.iter().all(Option::is_none) {
            let error = Error::new(codes::INVALID_OPTIONS, "prune requires a limit");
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
        let mut counted = HashSet::new();
        let mut bytes = 0;
        for (index, checkpoint) in self.read_all()?.into_iter().enumerate() {
            signal.check()?;
            let too_old = options.max_age_ms.is_some_and(|age| {
                time::parse_iso(&checkpoint.created_at)
                    .is_some_and(|at| i128::from(now - at) >= i128::from(age))
            });
            for hash in hashes_of(&checkpoint.files) {
                if counted.insert(hash.to_owned()) {
                    bytes += self.0.objects.size(hash);
                }
            }
            let too_much = index > 0 && options.max_bytes.is_some_and(|max| bytes > max);
            if too_old || too_much || options.keep.is_some_and(|keep| index as u64 >= keep) {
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
        let turn = signal.clone();
        self.in_turn(&turn, move || {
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
            let kept = if options.force {
                store.keep_overwritten(&manifest, target, &options, &signal)?
            } else {
                None
            };
            let inner = &store.0;
            let result = restore::restore(
                &manifest,
                target,
                &inner.cwd,
                &inner.objects,
                &options,
                &signal,
            );
            // The copy is made already; a side that cannot be read now must not hide the result.
            if let Some(kept) = kept {
                let _ = store.record_after_now(&kept, None, None, &Abort::new());
            }
            // A restore that fails halfway has changed files too.
            store.mutated();
            result
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_ended_in_the_millisecond_a_command_starts_is_not_written_during_it() {
        let folder = fl_base::testing::temp_dir();
        std::fs::write(folder.join("a.txt"), "one").unwrap();
        let store = CheckpointStore::new(&folder, None);
        let capture = CheckpointCapture {
            paths: vec!["a.txt".to_owned()],
            label: "test".to_owned(),
            tool: "bash".to_owned(),
            ..CheckpointCapture::default()
        };
        let made = store.capture_now(capture, &Abort::new()).unwrap();
        store
            .record_after_now(&made.id, None, None, &Abort::new())
            .unwrap();
        let ended = store.read(&made.id).unwrap().finalized_at.unwrap();
        let ended = time::parse_iso(&ended).unwrap();
        assert!(store.written_since(ended).is_empty());
        assert!(store.written_since(ended - 1).contains_key("a.txt"));

        store.note_saved("b.txt", "hash");
        let saved = store.saved()[0].0;
        assert!(!store.written_since(saved).contains_key("b.txt"));
        assert!(store.written_since(saved - 1).contains_key("b.txt"));
    }
}
