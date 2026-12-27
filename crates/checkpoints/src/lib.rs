//! Checkpoints of a workspace: what a step changed, kept so that it can be undone and redone.

mod formats;
mod manifest;
mod objects;
mod paths;
mod restore;
mod shadow_git;
mod shell;
mod shell_gap;
mod shell_record;
mod snapshot_index;
mod snapshot_nested;
mod snapshot_sort;
mod snapshot_steps;
mod snapshot_types;
mod snapshots;
mod store;

pub use fl_base::hash::sha256_hex as hash_bytes;
pub use objects::ObjectStore;
pub use shell::{SHELL_CHECKPOINT_BUDGET, ShellCheckpointBudget, ShellCheckpointService};
pub use snapshot_types::{CaptureRequest, Snapshot, SnapshotLimits, Unavailable};
pub use snapshots::WorkspaceSnapshots;
pub use store::{CheckpointStore, PruneOptions, PruneResult};
