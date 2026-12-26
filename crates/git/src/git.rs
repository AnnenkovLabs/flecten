//! What a chat does with its repository.

mod actions;
mod branches;
mod changes;
mod commit;
mod default_branch;
mod deps;
mod exec;
mod lines;
mod origin;
mod publish;
mod push;
mod refs;
mod spawn;
mod status;
mod watch;
mod writing;

pub use actions::run_git_action;
pub use branches::{list_branches, switch_branch};
pub use commit::{CommitInput, commit_files, selected_files, stage_files};
pub use default_branch::default_branch;
pub use deps::{ActionDeps, OpenPull, OpenPullInput, Progress, SandboxBranch};
pub use exec::{Binary, CommandResult, LineSink, RunOptions, git_error, must_git, repo_top, run};
pub use origin::{Origin, parse_origin, repository_of};
pub use push::PUSH_TIMEOUT;
pub use refs::{GitDirs, SelectedRemote, Upstream, current_branch, git_dirs, selected_remote};
pub use status::{GitState, git_operation, read_git, read_git_state};
pub use watch::{GitWatch, watch_git};
pub use writing::{Generate, PullText, Written, branch_name, commit_message, pull_text};
