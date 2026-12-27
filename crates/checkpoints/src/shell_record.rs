//! The second half of a shell checkpoint: what changed between the two snapshots, saved.

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use fl_base::hash::sha256_hex;
use fl_base::strings::locale_compare;
use fl_base::{Abort, BoxFuture, Result, time};
use fl_ports::{
    CheckpointCapture, Checkpoints, FileImage, FileImages, ShellCheckpointLimits,
    ShellCheckpointRequest, ShellCheckpointStep, ShellCheckpointSummary,
};
use tokio::time::Instant;

use crate::formats::{EXECUTABLE_MODE, TreeChange, parse_batch, parse_batch_check, parse_raw_diff};
use crate::paths::{mode_of, regular_file};
use crate::shadow_git::Call;
use crate::shell::SHELL_CHECKPOINT_BUDGET;
use crate::shell_gap::{EARLIER, Gap, LIMIT, MISSING, SHARED, SPECIAL, STALE, TIME};
use crate::snapshot_sort::look;
use crate::snapshot_types::{CaptureRequest, Snapshot, Unavailable};
use crate::snapshots::{Hold, WorkspaceSnapshots};
use crate::store::CheckpointStore;

pub(crate) struct Recorder {
    pub snapshots: WorkspaceSnapshots,
    pub store: CheckpointStore,
    pub limits: ShellCheckpointLimits,
}

/// A shell step under way.
pub(crate) struct Finish {
    pub recorder: Arc<Recorder>,
    pub request: ShellCheckpointRequest,
    pub started_at: String,
    pub before: Result<Snapshot, Unavailable>,
    pub hold: Hold,
}

fn unavailable(reason: impl Into<String>, took_ms: u64) -> ShellCheckpointSummary {
    ShellCheckpointSummary {
        unavailable: Some(reason.into()),
        took_ms,
        ..ShellCheckpointSummary::default()
    }
}

impl ShellCheckpointStep for Finish {
    fn finish(self: Box<Self>) -> BoxFuture<'static, ShellCheckpointSummary> {
        Box::pin(async move {
            let Finish {
                recorder,
                request,
                started_at,
                before,
                hold,
            } = *self;
            let before = match before {
                Ok(before) => before,
                Err(failed) => return unavailable(failed.reason, failed.took_ms),
            };
            let started = Instant::now();
            let deadline = started + SHELL_CHECKPOINT_BUDGET.after + SHELL_CHECKPOINT_BUDGET.save;
            let spent = || before.took_ms + started.elapsed().as_millis() as u64;
            let after = recorder
                .snapshots
                .capture(CaptureRequest {
                    deadline: started + SHELL_CHECKPOINT_BUDGET.after,
                    include: Vec::new(),
                    reuse_previous: false,
                })
                .await;
            let released = recorder.snapshots.release(hold, &before, deadline).await;
            if released.is_err() {
                return unavailable(TIME, spent());
            }
            let after = match after {
                Ok(Ok(after)) => after,
                Ok(Err(failed)) => {
                    return unavailable(failed.reason, before.took_ms + failed.took_ms);
                }
                Err(error) => return unavailable(error.message, spent()),
            };
            let recorded = recorder
                .record(&before, &after, request, started_at, deadline)
                .await;
            recorder.snapshots.restore_cached(after);
            match recorded {
                Ok(mut summary) => {
                    summary.took_ms = spent();
                    summary
                }
                Err(error) => unavailable(error.message, spent()),
            }
        })
    }
}

/// Whether a file that is new to the snapshot was there before the command: git ignored it until
/// the command changed the rules. An undo must not delete it.
fn existed_before(path: &Path, started: i64, new_rules: bool) -> bool {
    /// The clock of a file system runs a few milliseconds behind.
    const LAG: i64 = 50;
    let Ok(info) = fs::symlink_metadata(path) else {
        return false;
    };
    let millis = |time: SystemTime| {
        let since = time.duration_since(UNIX_EPOCH).ok()?;
        i64::try_from(since.as_millis()).ok()
    };
    let earlier = |at: Option<i64>| at.is_some_and(|at| at + LAG < started);
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // Every write and rename moves this time forward, so nothing touched the file since.
        if earlier(Some(info.ctime() * 1000 + info.ctime_nsec() / 1_000_000)) {
            return true;
        }
    }
    new_rules && earlier(info.created().ok().and_then(millis))
}

fn summary(gap: &Gap) -> ShellCheckpointSummary {
    ShellCheckpointSummary {
        gap: gap.value(),
        ..ShellCheckpointSummary::default()
    }
}

fn input(changes: &[TreeChange]) -> Vec<u8> {
    let mut ids: Vec<&String> = changes.iter().flat_map(TreeChange::ids).collect();
    ids.sort();
    ids.dedup();
    ids.iter()
        .flat_map(|id| [id.as_str(), "\n"])
        .collect::<String>()
        .into_bytes()
}

impl Recorder {
    /// Git knows only whether a file is executable; the other permissions of a file that is still
    /// there are kept, so an undo does not open up a private file.
    fn mode(&self, path: &str, git_mode: &str) -> u32 {
        let executable = git_mode == EXECUTABLE_MODE;
        let on_disk = regular_file(self.store.cwd(), path)
            .ok()
            .and_then(|(_, info)| mode_of(&info?));
        // A file that is gone has only what was seen of it before.
        let known = on_disk.or_else(|| self.snapshots.0.state().private.get(path).copied());
        match known {
            Some(mode) if cfg!(unix) && (mode & 0o100 != 0) == executable => mode,
            _ if executable => 0o755,
            _ => 0o644,
        }
    }

    async fn record(
        &self,
        before: &Snapshot,
        after: &Snapshot,
        request: ShellCheckpointRequest,
        started_at: String,
        deadline: Instant,
    ) -> Result<ShellCheckpointSummary> {
        let git = &self.snapshots.0.git;
        let mut gap = Gap::default();
        for (path, stamp) in after.stale.iter() {
            if before.stale.get(path) != Some(stamp) {
                gap.add(1, STALE);
            }
        }
        for (path, stamp) in before.stale.iter() {
            let now = look(&git.work_tree, path).1;
            // The files that time ran out for have no stamp; only their end can be seen.
            let changed = now != *stamp && (stamp != "timeout" || now == "missing");
            if changed && !after.stale.contains_key(path) {
                gap.add(1, STALE);
            }
        }
        if before.tree == after.tree {
            return Ok(summary(&gap));
        }
        let args = [
            "diff-tree",
            "-r",
            "-z",
            "--raw",
            "--no-renames",
            &before.tree,
            &after.tree,
        ];
        let diff = git.run(&args, Call::until(deadline)).await?;
        if diff.code != 0 || diff.timed_out {
            gap.add(0, TIME);
            return Ok(summary(&gap));
        }
        let mut changes = parse_raw_diff(&diff.stdout);
        changes.retain(|change| {
            if change.is_special() {
                gap.add(1, SPECIAL);
                return false;
            }
            // A path that is stale on either side has no trustworthy content for that side.
            !before.stale.contains_key(&change.path) && !after.stale.contains_key(&change.path)
        });
        let started = time::parse_iso(&started_at).unwrap_or_default();
        let new_rules = changes
            .iter()
            .any(|change| change.path.rsplit('/').next() == Some(".gitignore"));
        changes.retain(|change| {
            let earlier = change.before_id.is_none()
                && existed_before(&git.work_tree.join(&change.path), started, new_rules);
            if earlier {
                gap.add(1, EARLIER);
            }
            !earlier
        });
        let others = self.store.written_since(started);
        let chosen = self.within_limits(changes, &mut gap, deadline).await?;
        if chosen.is_empty() {
            return Ok(summary(&gap));
        }
        let call = Call {
            input: Some(input(&chosen)),
            ..Call::until(deadline)
        };
        let batch = git.run(&["cat-file", "--batch"], call).await?;
        if batch.code != 0 || batch.timed_out {
            gap.add(chosen.len() as u64, TIME);
            return Ok(summary(&gap));
        }
        let blobs = parse_batch(&batch.stdout);
        let (mut befores, mut afters) = (FileImages::new(), FileImages::new());
        let mut paths = Vec::new();
        for change in chosen {
            if change.ids().any(|id| !blobs.contains_key(id.as_str())) {
                gap.add(1, MISSING);
                continue;
            }
            if let Some(hash) = others.get(&change.path) {
                let content = change.after_id.as_deref().and_then(|id| blobs.get(id));
                if content.map(|content| sha256_hex(content)) != *hash {
                    gap.add(1, SHARED);
                }
                continue;
            }
            let image = |id: &Option<String>, git_mode: &str| {
                let content = blobs.get(id.as_deref()?)?.to_vec();
                Some(FileImage {
                    content,
                    mode: Some(self.mode(&change.path, git_mode)),
                })
            };
            befores.insert(
                change.path.clone(),
                image(&change.before_id, &change.before_mode),
            );
            afters.insert(
                change.path.clone(),
                image(&change.after_id, &change.after_mode),
            );
            paths.push(change.path);
        }
        if paths.is_empty() {
            return Ok(summary(&gap));
        }
        let count = paths.len() as u64;
        let signal = Abort::timeout(deadline.saturating_duration_since(Instant::now()));
        let capture = CheckpointCapture {
            paths,
            label: request.label,
            tool: request.tool,
            session_id: Some(request.session_id),
            before: befores,
            after: Some(afters),
            gap: gap.value(),
            command: Some(request.command),
            started_at: Some(started_at),
        };
        match self.store.capture(capture, signal.clone()).await {
            Ok(saved) => Ok(ShellCheckpointSummary {
                id: Some(saved.id),
                files: saved.files.len() as u64,
                bytes: saved.bytes,
                ..summary(&gap)
            }),
            Err(_) if signal.is_aborted() => {
                gap.add(count, TIME);
                Ok(summary(&gap))
            }
            Err(error) => Err(error),
        }
    }

    /// The changes that fit, taken in the order of their paths.
    async fn within_limits(
        &self,
        mut changes: Vec<TreeChange>,
        gap: &mut Gap,
        deadline: Instant,
    ) -> Result<Vec<TreeChange>> {
        let input = input(&changes);
        if input.is_empty() {
            return Ok(changes);
        }
        let call = Call {
            input: Some(input),
            ..Call::until(deadline)
        };
        let git = &self.snapshots.0.git;
        let check = git.run(&["cat-file", "--batch-check"], call).await?;
        if check.code != 0 || check.timed_out {
            gap.add(changes.len() as u64, TIME);
            return Ok(Vec::new());
        }
        let sizes = parse_batch_check(&check.stdout);
        changes.sort_by(|left, right| locale_compare(&left.path, &right.path));
        let (mut kept, mut bytes) = (0, 0);
        changes.retain(|change| {
            let size: u64 = change.ids().filter_map(|id| sizes.get(id)).sum();
            if kept >= self.limits.max_files || bytes + size > self.limits.max_bytes {
                gap.add(1, LIMIT);
                gap.bytes += size;
                return false;
            }
            kept += 1;
            bytes += size;
            true
        });
        Ok(changes)
    }
}
