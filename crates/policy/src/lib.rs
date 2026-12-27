//! What a session may do: the shell reader, the permission rules, the paths of the sandbox and the
//! protection of secrets from a model provider.

mod critical_paths;
mod destructive;
mod engine;
mod holds;
mod implied_paths;
mod lines_refusal;
mod protection;
mod read_only;
mod sandbox;
mod shell;
mod temp_paths;

pub use critical_paths::{
    CriticalPathInput, CriticalPaths, Platform, chat_closed_paths, critical_paths,
};
pub use destructive::{
    DEFAULT_DESTRUCTIVE_RULES, DestructiveMatch, DestructiveReach, DestructiveRule, Operands,
    TargetVerdict, classify_targets, find_destructive,
};
pub use engine::{
    Remember, RuleEngine, RuleEngineOptions, grant_label, permission_policy_key,
    permission_request_key,
};
pub use holds::{
    Hold, approved_plan, hold_refusal, is_held, restore_plan_hold, set_approved_plan, set_hold,
};
pub use implied_paths::implied_paths;
pub use lines_refusal::{CLOSED_NOTE, LinesRefusal, PROJECT_NOTE, ProjectRoots, READ_ONLY_NOTE};
pub use protection::{Protection, Vault};
pub use read_only::is_read_only_command;
pub use sandbox::{WorkspacePolicy, WorkspacePolicyOptions};
pub use shell::{
    RedirectOp, ShellParse, ShellRedirect, ShellWord, SimpleCommand, SshResources, is_assignment,
    parse_shell, program_name, shell_paths, ssh_resources,
};
pub use temp_paths::{default_temp_paths, default_temp_permission_rules};
