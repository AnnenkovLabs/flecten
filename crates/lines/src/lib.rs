//! Lines: the teammate that keeps threads, watches the person's projects and starts work in them.

mod actions;
mod approval_risk;
mod ask_person;
mod awareness;
mod check;
mod delegate;
mod delivery;
mod desktop;
mod gate;
mod greeting;
mod hand_off;
mod inbox;
mod jobs;
mod line;
mod line_chat;
mod lost_tasks;
mod manage;
mod model;
mod needs;
mod notes;
mod options;
mod owed;
mod perform;
mod plugin_process;
mod plugins;
mod project;
mod projection;
mod queue;
mod relay;
mod requests;
mod runtime;
mod scout;
mod snoozes;
mod task_list;
mod task_sandbox;
mod task_status;
mod tasks;
mod templates;
mod tick;
mod tools;
mod voice;
mod voice_provider;
mod wake;
mod watch_run;
mod watch_tool;
mod watches;

use std::sync::{Mutex, MutexGuard, PoisonError};

pub use actions::{Shown, action, undo};
pub use approval_risk::{LiveApproval, StaysInside, critical};
pub use ask_person::{Operation, ask_person};
pub use delegate::Delegated;
pub use inbox::{Inbox, InboxItem};
pub use line::Line;
pub use needs::require_fields;
pub use options::{Notify, Options, OptionsFor, ReadConfig, SaveSettings};
pub use projection::Projection;
pub use requests::{Approval, Pending, Response, ThreadAnswer};
pub use runtime::LinesRuntime;
pub use task_sandbox::FinishedSandbox;
pub use tasks::{Renamed, TaskDeps, Tasks, in_scope};
pub use templates::line_templates;
pub use voice::late;
pub use wake::{Explained, GithubPrompt, Wake};

/// A panic of another holder does not make the data unusable.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
