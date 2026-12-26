//! A chat with a Talker and a Worker: two sessions behind one handle.

mod control;
mod core;
mod create;
mod events;
mod execution;
mod handle;
mod roles;
mod send;
mod wake;

pub use create::{ConversationSetup, create_conversation};
pub use roles::{ConfigureRoles, RoleOptions};
