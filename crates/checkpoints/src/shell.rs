//! Checkpoints around bash, terminal input and background jobs.

use std::sync::Arc;
use std::time::Duration;

use fl_base::{BoxFuture, Result, time};
use fl_ports::{
    IgnoredFiles, ShellCheckpointLimits, ShellCheckpointRequest, ShellCheckpointStep,
    ShellCheckpoints,
};
use futures_util::FutureExt;
use tokio::time::Instant;

use crate::shell_record::{Finish, Recorder};
use crate::snapshot_types::CaptureRequest;
use crate::snapshots::WorkspaceSnapshots;
use crate::store::CheckpointStore;

/// The time a shell command may spend on its checkpoint.
#[derive(Debug, Clone, Copy)]
pub struct ShellCheckpointBudget {
    pub before: Duration,
    pub after: Duration,
    pub save: Duration,
}

/// 5 s in total.
pub const SHELL_CHECKPOINT_BUDGET: ShellCheckpointBudget = ShellCheckpointBudget {
    before: Duration::from_millis(1500),
    after: Duration::from_millis(1500),
    save: Duration::from_millis(2000),
};

/// The shell checkpoints of one workspace.
pub struct ShellCheckpointService {
    recorder: Arc<Recorder>,
}

impl ShellCheckpointService {
    /// Keeps what `snapshots` see change in `store`.
    pub fn new(
        snapshots: WorkspaceSnapshots,
        store: CheckpointStore,
        limits: ShellCheckpointLimits,
    ) -> Self {
        let watched = Arc::downgrade(&snapshots.0);
        store.on_mutate(Box::new(move || {
            let inner = watched.upgrade();
            if let Some(inner) = &inner {
                WorkspaceSnapshots(inner.clone()).mark_dirty();
            }
            inner.is_some()
        }));
        Self {
            recorder: Arc::new(Recorder {
                snapshots,
                store,
                limits,
            }),
        }
    }

    /// Waits for the first full capture: `None` when snapshots work, otherwise why not.
    pub fn ready(&self) -> BoxFuture<'static, Option<String>> {
        self.recorder.snapshots.warm()
    }
}

impl ShellCheckpoints for ShellCheckpointService {
    fn limits(&self) -> ShellCheckpointLimits {
        self.recorder.limits
    }

    fn begin(
        &self,
        request: ShellCheckpointRequest,
    ) -> BoxFuture<'_, Result<Box<dyn ShellCheckpointStep>>> {
        let recorder = self.recorder.clone();
        Box::pin(async move {
            let started = Instant::now();
            let started_at = time::now_iso();
            let hold = recorder.snapshots.hold();
            let before = recorder
                .snapshots
                .capture(CaptureRequest {
                    deadline: started + SHELL_CHECKPOINT_BUDGET.before,
                    include: request.include.clone(),
                    reuse_previous: true,
                })
                .await?;
            let step = Finish {
                recorder,
                request,
                started_at,
                before,
                hold,
            };
            Ok(Box::new(step) as Box<dyn ShellCheckpointStep>)
        })
    }

    fn ignored<'a>(&'a self, paths: &'a [String]) -> BoxFuture<'a, Result<IgnoredFiles>> {
        Box::pin(async move {
            let Recorder {
                snapshots, limits, ..
            } = &*self.recorder;
            let deadline = Instant::now() + SHELL_CHECKPOINT_BUDGET.before;
            let most = limits.max_files.saturating_add(1) as usize;
            let (files, mut partial) = snapshots.ignored_files(paths, most, deadline).await?;
            let mut bytes = 0;
            for path in &files {
                if Instant::now() >= deadline {
                    partial = true;
                    break;
                }
                let path = snapshots.0.git.work_tree.join(path);
                bytes += std::fs::symlink_metadata(path).map_or(0, |info| info.len());
                if bytes > limits.max_bytes {
                    break;
                }
            }
            let unsaved = snapshots.unsaved(paths, deadline).await?;
            let files = files.len() as u64;
            Ok(IgnoredFiles {
                files,
                bytes,
                over: partial || files > limits.max_files || bytes > limits.max_bytes,
                unsaved,
            })
        })
    }

    fn status(&self) -> BoxFuture<'_, Option<String>> {
        let ready = self.ready().now_or_never();
        let status = ready.unwrap_or_else(|| Some("indexing workspace files".to_owned()));
        Box::pin(std::future::ready(status))
    }
}
