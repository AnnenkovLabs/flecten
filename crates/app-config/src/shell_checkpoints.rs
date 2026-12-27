use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_base::paths::project_paths;
use fl_base::{Abort, Result};
use fl_checkpoints::{
    CheckpointStore, PruneOptions, PruneResult, ShellCheckpointService, SnapshotLimits,
    WorkspaceSnapshots,
};
use fl_config::{CheckpointsConfig, HarnessConfig};
use fl_ports::ShellCheckpointLimits;
use serde::Serialize;
use tokio::task::JoinHandle;

const DAY_MS: u64 = 86_400_000;
/// What the undo of one project may take on disk, however many checkpoints it has.
const MAX_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// Snapshots around bash and terminal commands live in a shadow git under `.flecten/shadow`,
/// apart from the user's repository. Warming runs in the background; must be called inside a
/// tokio runtime.
pub fn shell_checkpoints_for(
    cwd: &Path,
    config: &HarnessConfig,
    store: &CheckpointStore,
) -> Option<Arc<ShellCheckpointService>> {
    let settings = config.checkpoints;
    if !settings.shell {
        return None;
    }
    let state = project_paths(cwd).flecten.join("shadow");
    let snapshots = WorkspaceSnapshots::new(cwd, &state, SnapshotLimits::default());
    let limits = ShellCheckpointLimits {
        max_files: settings.max_files,
        max_bytes: settings.max_megabytes * 1024 * 1024,
    };
    let service = Arc::new(ShellCheckpointService::new(
        snapshots,
        store.clone(),
        limits,
    ));
    fl_base::task::spawn("warm shell snapshots", {
        let warming = service.ready();
        Box::pin(async move {
            warming.await;
        })
    });
    Some(service)
}

/// Whether shell snapshots work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ShellSnapshotStatus {
    Ready,
    Indexing,
    Off,
    Unavailable,
}

/// The status of shell snapshots and why, for the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ShellCheckpointState {
    pub state: ShellSnapshotStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

fn state(state: ShellSnapshotStatus, reason: Option<&str>) -> ShellCheckpointState {
    ShellCheckpointState {
        state,
        reason: reason.map(str::to_owned),
    }
}

struct Current {
    settings: Option<CheckpointsConfig>,
    service: Option<Arc<ShellCheckpointService>>,
    state: ShellCheckpointState,
    warming: Vec<JoinHandle<()>>,
}

/// Shell snapshots of the app.
pub struct ShellSnapshots {
    cwd: PathBuf,
    store: CheckpointStore,
    project: bool,
    current: Arc<Mutex<Current>>,
}

fn lock(current: &Mutex<Current>) -> MutexGuard<'_, Current> {
    current.lock().unwrap_or_else(PoisonError::into_inner)
}

impl ShellSnapshots {
    /// Off until `configure`; `project` is false for a chat without a project folder.
    pub fn new(cwd: &Path, store: CheckpointStore, project: bool) -> Self {
        let current = Current {
            settings: None,
            service: None,
            state: state(ShellSnapshotStatus::Off, None),
            warming: Vec::new(),
        };
        Self {
            cwd: cwd.to_owned(),
            store,
            project,
            current: Arc::new(Mutex::new(current)),
        }
    }

    pub fn service(&self) -> Option<Arc<ShellCheckpointService>> {
        lock(&self.current).service.clone()
    }

    pub fn state(&self) -> ShellCheckpointState {
        lock(&self.current).state.clone()
    }

    /// Waits for background indexing, whose git processes hold the folder.
    pub async fn settled(&self) {
        let warming = std::mem::take(&mut lock(&self.current).warming);
        for task in warming {
            // A panic was already logged.
            task.await.ok();
        }
    }

    /// Rebuilds snapshots only when their settings change: warming a big tree costs time.
    pub fn configure(&self, config: &HarnessConfig) {
        let mut current = lock(&self.current);
        if !self.project {
            current.service = None;
            let reason = Some("Open a project folder to enable shell snapshots");
            current.state = state(ShellSnapshotStatus::Off, reason);
            return;
        }
        if current.settings == Some(config.checkpoints) {
            return;
        }
        current.settings = Some(config.checkpoints);
        current.service = shell_checkpoints_for(&self.cwd, config, &self.store);
        let Some(service) = current.service.clone() else {
            let reason = Some("disabled in settings (checkpoints.shell)");
            current.state = state(ShellSnapshotStatus::Off, reason);
            return;
        };
        current.state = state(
            ShellSnapshotStatus::Indexing,
            Some("indexing workspace files"),
        );
        let shared = self.current.clone();
        let task = fl_base::task::spawn(
            "shell snapshot state",
            Box::pin(async move {
                let reason = service.ready().await;
                let mut current = lock(&shared);
                if current
                    .service
                    .as_ref()
                    .is_some_and(|s| Arc::ptr_eq(s, &service))
                {
                    current.state = match reason {
                        Some(reason) => state(ShellSnapshotStatus::Unavailable, Some(&reason)),
                        None => state(ShellSnapshotStatus::Ready, None),
                    };
                }
            }),
        );
        current.warming.retain(|task| !task.is_finished());
        current.warming.push(task);
    }
}

/// Drops checkpoints beyond `keep` and older than `maxAgeDays`, with their unreferenced objects.
pub async fn prune_checkpoints(
    store: &CheckpointStore,
    config: &HarnessConfig,
) -> Result<PruneResult> {
    let options = PruneOptions {
        keep: Some(config.checkpoints.keep),
        max_age_ms: Some(config.checkpoints.max_age_days.saturating_mul(DAY_MS)),
        max_bytes: Some(MAX_BYTES),
    };
    store.prune(options, Abort::new()).await
}
