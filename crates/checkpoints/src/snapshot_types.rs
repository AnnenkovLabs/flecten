//! What a snapshot is, what it may cost and how it is asked for.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use tokio::time::Instant;

/// How much a snapshot may cost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SnapshotLimits {
    /// Larger files are not snapshotted; their changes are reported as a gap.
    pub max_file_bytes: u64,
    /// Paths for each `update-index` call, so none holds the index lock for long.
    pub chunk_paths: usize,
    /// A larger shadow storage is kept and reported as unavailable.
    pub max_shadow_bytes: u64,
    /// Larger workspaces are refused before hashing.
    pub max_paths: usize,
    pub max_capture_bytes: u64,
    /// The warm-up in the background cannot outlive this.
    pub setup: Duration,
}

impl Default for SnapshotLimits {
    fn default() -> Self {
        Self {
            max_file_bytes: 16 * 1024 * 1024,
            chunk_paths: 2000,
            max_shadow_bytes: 1024 * 1024 * 1024,
            max_paths: 50_000,
            max_capture_bytes: 256 * 1024 * 1024,
            setup: Duration::from_secs(5),
        }
    }
}

/// One captured state of the workspace.
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    /// The git tree of it.
    pub tree: String,
    /// Paths the tree may not reflect (too large, not a regular file, out of time), with the size
    /// and time of what was on disk, so a later capture can tell whether they changed.
    pub stale: Arc<HashMap<String, String>>,
    /// Ignored files added for this capture; `release` drops them from the index.
    pub forced: Vec<String>,
    pub took_ms: u64,
    /// The state of the index that the tree was written from.
    pub(crate) generation: u64,
}

/// Why there is no snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unavailable {
    pub reason: String,
    pub took_ms: u64,
}

/// What a capture is asked for.
#[derive(Debug, Clone)]
pub struct CaptureRequest {
    /// The capture gives up instead of running past it.
    pub deadline: Instant,
    /// Ignored files that must be captured too, as `rm -rf build` targets.
    pub include: Vec<String>,
    /// Reuse the snapshot of the capture before when nothing changed.
    pub reuse_previous: bool,
}
