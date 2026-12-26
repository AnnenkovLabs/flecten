//! Taking a checkpoint, completing it and comparing its sides.

use std::collections::{HashMap, HashSet};
use std::fs;

use fl_base::hash::sha256_hex;
use fl_base::{Abort, Error, Result, time};
use fl_ports::codes::checkpoint as codes;
use fl_ports::{
    Checkpoint, CheckpointCapture, CheckpointChange, CheckpointDiff, CheckpointDiffFile,
    CheckpointFile, CheckpointGap, FileImage, FileImages,
};

use super::CheckpointStore;
use crate::manifest;
use crate::paths::{mode_of, normalize_path, regular_file};

/// Object writes run a few dozen at a time: shell checkpoints can hold thousands of files.
const WRITERS: usize = 32;

/// `work` on every item, on up to `WRITERS` threads, in the order of the items.
fn in_parallel<T: Sync, R: Send>(
    items: &[T],
    work: &(dyn Fn(&T) -> Result<R> + Sync),
) -> Result<Vec<R>> {
    if items.len() < 2 {
        return items.iter().map(work).collect();
    }
    std::thread::scope(|scope| {
        let workers: Vec<_> = items
            .chunks(items.len().div_ceil(WRITERS))
            .map(|chunk| scope.spawn(|| chunk.iter().map(work).collect::<Result<Vec<R>>>()))
            .collect();
        let mut out = Vec::with_capacity(items.len());
        for worker in workers {
            let part = worker
                .join()
                .map_err(|_| Error::internal("a checkpoint writer failed"))?;
            out.extend(part?);
        }
        Ok(out)
    })
}

fn invalid(message: impl Into<String>) -> Error {
    Error::new(codes::INVALID_OPTIONS, message)
}

/// The given images under their normalized paths; only captured paths may appear.
fn normalize_images(
    store: &CheckpointStore,
    images: FileImages,
    paths: &HashSet<&str>,
) -> Result<FileImages> {
    let count = images.len();
    let mut normalized = FileImages::new();
    for (input, image) in images {
        let path = normalize_path(store.cwd(), &input)?;
        if image.as_ref().and_then(|image| image.mode) > Some(0o777) {
            return Err(invalid(format!("Invalid pre-image for {path}")));
        }
        if !paths.contains(path.as_str()) {
            return Err(invalid("pre-images must cover the captured paths"));
        }
        normalized.insert(path, image);
    }
    if normalized.len() != count {
        return Err(invalid("pre-images must cover the captured paths"));
    }
    Ok(normalized)
}

/// A file with its hashes and the sizes of the objects behind them.
struct Stored {
    file: CheckpointFile,
    sizes: Vec<(String, u64)>,
}

fn collect(stored: Vec<Stored>) -> (Vec<CheckpointFile>, HashMap<String, u64>) {
    let mut sizes = HashMap::new();
    let files = stored
        .into_iter()
        .map(|stored| {
            sizes.extend(stored.sizes);
            stored.file
        })
        .collect();
    (files, sizes)
}

impl CheckpointStore {
    fn current_image(&self, path: &str) -> Result<Option<FileImage>> {
        let (absolute, info) = regular_file(self.cwd(), path)?;
        let Some(info) = info else {
            return Ok(None);
        };
        let content = fs::read(&absolute).map_err(|error| Error::file("read", &absolute, error))?;
        Ok(Some(FileImage {
            content,
            mode: mode_of(&info),
        }))
    }

    fn keep(
        &self,
        image: &FileImage,
        sizes: &mut Vec<(String, u64)>,
        signal: &Abort,
    ) -> Result<String> {
        let hash = self.0.objects.store(&image.content, signal)?;
        sizes.push((hash.clone(), image.content.len() as u64));
        Ok(hash)
    }

    pub(super) fn capture_now(
        &self,
        capture: CheckpointCapture,
        signal: &Abort,
    ) -> Result<Checkpoint> {
        let mut seen = HashSet::new();
        let mut paths = Vec::new();
        for path in &capture.paths {
            let path = normalize_path(self.cwd(), path)?;
            if seen.insert(path.clone()) {
                paths.push(path);
            }
        }
        if paths.is_empty() || capture.label.is_empty() || capture.tool.is_empty() {
            return Err(invalid("capture needs paths, label and tool"));
        }
        if capture.session_id.as_deref() == Some("") {
            return Err(invalid("sessionId is empty"));
        }
        let wanted: HashSet<&str> = paths.iter().map(String::as_str).collect();
        let before = normalize_images(self, capture.before, &wanted)?;
        let after = capture
            .after
            .map(|images| normalize_images(self, images, &wanted))
            .transpose()?;
        if after
            .as_ref()
            .is_some_and(|after| after.len() != paths.len())
        {
            return Err(invalid("pre-images must cover the captured paths"));
        }

        self.create_folders()?;
        let stored = in_parallel(&paths, &|path| {
            signal.check()?;
            let read;
            let image = match before.get(path) {
                Some(given) => given,
                None => {
                    read = self.current_image(path)?;
                    &read
                }
            };
            let mut sizes = Vec::new();
            let mut file = CheckpointFile {
                path: path.clone(),
                before_hash: None,
                after_hash: None,
                mode: None,
            };
            if let Some(image) = image {
                file.before_hash = Some(self.keep(image, &mut sizes, signal)?);
                file.mode = image.mode;
            }
            if let Some(Some(post)) = after.as_ref().and_then(|after| after.get(path)) {
                file.after_hash = Some(self.keep(post, &mut sizes, signal)?);
                file.mode = file.mode.or(post.mode);
            }
            Ok(Stored { file, sizes })
        })?;
        let (files, sizes) = collect(stored);

        let checkpoint = Checkpoint {
            id: manifest::next_id(),
            created_at: time::now_iso(),
            label: capture.label,
            tool: capture.tool,
            session_id: capture.session_id,
            bytes: self.0.objects.sum_bytes(&files, &sizes)?,
            files,
            finalized_at: after.is_some().then(time::now_iso),
            started_at: capture.started_at,
            command: capture.command,
            gap: capture.gap,
        };
        manifest::write(&self.0.manifests, &checkpoint, signal)?;
        self.mutated();
        Ok(checkpoint)
    }

    pub(super) fn record_after_now(
        &self,
        id: &str,
        after: Option<FileImages>,
        gap: Option<CheckpointGap>,
        signal: &Abort,
    ) -> Result<Checkpoint> {
        let mut checkpoint = self.read(id)?;
        let wanted = checkpoint.files.iter().map(|file| file.path.as_str());
        let after = normalize_images(self, after.unwrap_or_default(), &wanted.collect())?;
        let stored = in_parallel(&checkpoint.files, &|current| {
            signal.check()?;
            let read;
            let image = match after.get(&current.path) {
                Some(given) => given,
                None => {
                    read = self.current_image(&current.path)?;
                    &read
                }
            };
            let mut sizes = Vec::new();
            let mut file = current.clone();
            file.after_hash = None;
            if let Some(image) = image {
                file.after_hash = Some(self.keep(image, &mut sizes, signal)?);
                if file.before_hash.is_none() {
                    file.mode = file.mode.or(image.mode);
                }
            }
            Ok(Stored { file, sizes })
        })?;
        let (files, sizes) = collect(stored);
        checkpoint.bytes = self.0.objects.sum_bytes(&files, &sizes)?;
        checkpoint.files = files;
        checkpoint.finalized_at = Some(time::now_iso());
        checkpoint.gap = gap;
        manifest::write(&self.0.manifests, &checkpoint, &Abort::new())?;
        self.mutated();
        Ok(checkpoint)
    }

    /// An unfinished checkpoint is compared with the files as they are now.
    pub(super) fn diff_now(&self, id: &str, signal: &Abort) -> Result<CheckpointDiff> {
        let checkpoint = self.read(id)?;
        let mut files = Vec::with_capacity(checkpoint.files.len());
        for file in checkpoint.files {
            signal.check()?;
            let current = match checkpoint.finalized_at {
                Some(_) => None,
                None => self.current_image(&file.path)?,
            };
            let after = current
                .map(|image| sha256_hex(&image.content))
                .or(file.after_hash);
            let status = match (&file.before_hash, &after) {
                (None, Some(_)) => CheckpointChange::Added,
                (Some(_), None) => CheckpointChange::Deleted,
                (before, after) if before == after => CheckpointChange::Unchanged,
                _ => CheckpointChange::Modified,
            };
            files.push(CheckpointDiffFile {
                path: file.path,
                status,
                before_hash: file.before_hash,
                after_hash: after,
            });
        }
        Ok(CheckpointDiff {
            id: checkpoint.id,
            files,
        })
    }
}
