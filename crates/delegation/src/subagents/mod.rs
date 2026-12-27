//! Subagents: their kinds, one run of them, and the team of a chat.

mod builtin;
mod chat;
mod definitions;
mod delivery;
mod factory;
mod inheritance;
mod letters;
mod list;
mod mailbox;
mod registry;
mod restore;
mod result;
mod runner;
mod schema;
mod state;
mod tasks;
mod team;

pub use builtin::builtin_subagent_specs;
pub(crate) use builtin::spec;
pub use definitions::{
    BrokenDefinition, Definitions, MAX_SUBAGENT_DEFINITION_BYTES, generic_result_schema,
    load_subagent_definitions,
};
pub use factory::{CreateSubagentRuntimeOptions, SubagentRuntime, create_subagent_runtime};
pub use inheritance::{ParentRun, inherit_by_children};
pub use registry::{SubagentRegistry, merge_subagent_specs};
pub use result::parse_subagent_result;
pub use runner::RegistryRunner;
pub use tasks::{MAX_COMPLETED_SUBAGENTS, SubagentTasks};
