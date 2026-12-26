//! Twin speaks for the user. It learns their taste from what they wrote to agents, follows a chat
//! in a session of its own and says what they would say about the work.

mod agents;
mod answer;
mod edits;
mod episode;
mod evidence;
mod extraction;
mod factory;
mod import;
mod infer;
mod learn;
mod look;
mod media;
mod project;
mod state;
mod target;
mod toolkit;
mod tools;
mod trace;
mod training;
mod usage;
mod wake;
mod watch;
mod workspace;

pub use factory::{TwinDeps, create_twin};
pub use project::{CheckChoice, PickTarget, ProjectTwin, TwinOptions};
pub use target::TwinTarget;
pub use tools::TwinToolSet;
pub use watch::TwinAccess;
