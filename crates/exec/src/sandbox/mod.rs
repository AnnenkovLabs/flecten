//! Git worktrees that work as sandboxes: a branch, a folder and a block of ports of their own.
//!
//! Messages of the errors are written for the user; other code decides by `codes`.

mod git;
mod include;
mod manager;
mod model;
mod open;
mod patch;
mod ports;
mod registry;
mod setup;
mod status;
mod worktree;
mod written;

pub use git::{
    GitOptions, GitResult, LocatedRepo, Repo, git, locate_repo, must_git, nul_fields, repositories,
    tail,
};
pub use include::{INCLUDE_FILE, copy_included};
pub use manager::SandboxManager;
pub use model::{
    NewSandbox, SandboxApply, SandboxCreated, SandboxFinish, SandboxManagerOptions, SandboxView,
    sandbox_environment,
};
pub use patch::{apply_patch, commit_worktree, merged_into, sandbox_patch};
pub use ports::{PORT_BLOCK, block_usable, lease_ports, release_ports};
pub use registry::{
    SandboxOwner, SandboxOwnerKind, SandboxRecord, SandboxRegistry, SandboxState, is_sandbox_id,
    new_sandbox_id,
};
pub use setup::{SANDBOX_WAIT, SandboxProjectConfig, SetupResult, load_sandbox_config, run_setup};
pub use status::{WorktreeStatus, describe_work, worktree_status};
pub use worktree::{
    Checkout, CreatedWorktree, NewWorktree, SANDBOX_BRANCH_PREFIX, Worktree, comparable,
    create_worktree, ensure_excluded, exclude_state, list_checkouts, remove_worktree,
};

/// Codes of sandbox operations that could not be done.
pub mod codes {
    use fl_base::Code;

    pub const NOT_A_REPOSITORY: Code = Code::new("not_a_repository");
    pub const NO_COMMITS: Code = Code::new("no_commits");
    pub const GIT_FAILED: Code = Code::new("git_failed");
    pub const UNKNOWN_SANDBOX: Code = Code::new("unknown_sandbox");
    pub const HAS_CHANGES: Code = Code::new("has_changes");
    pub const PORTS_EXHAUSTED: Code = Code::new("ports_exhausted");
    pub const INVALID_CONFIG: Code = Code::new("invalid_config");
    pub const SETUP_FAILED: Code = Code::new("setup_failed");
}
