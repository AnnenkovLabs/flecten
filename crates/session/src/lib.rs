//! One chat with the model: its state, its queue, its approvals and the runs in it.

use std::sync::Arc;

mod active_run;
mod approvals;
mod available_tools;
mod before_run;
mod budget;
mod calibrated_profiles;
mod commands;
mod compact_command;
mod compaction;
mod connector_notice;
mod conversation;
mod delivery;
mod dispose;
mod event_bus;
mod extras;
mod failure;
mod follow_up;
mod hooks;
mod idle_compaction;
mod jobs;
mod kept_terminals;
mod media;
mod memory;
mod model_profile;
mod module_surface;
mod parts;
mod permission_intent;
mod persistence;
mod questions;
mod queue_commands;
mod run;
mod run_input;
mod run_options;
mod run_pass;
mod run_start;
mod runtime;
mod session;
mod session_view;
mod side_models;
mod stable_tools;
mod state;
mod steering;
mod tool_options;
mod wake;

pub use approvals::{ApprovalWaiters, CurrentPermissions, DEFAULT_APPROVAL_TIMEOUT};
pub use available_tools::{ToolConditions, hidden_tool_specs, run_tools};
pub use budget::{NowMs, SessionBudget};
pub use calibrated_profiles::{
    CalibratedModelProfile, calibrated_profile_key, calibrated_profiles_path,
    load_calibrated_profile, save_calibrated_profile,
};
pub use commands::{restored_message, restored_note};
pub use event_bus::EventBus;
pub use failure::failure_event;
pub use media::{AttachmentRequest, SessionAttachments, session_attachments};
pub use model_profile::{
    EditFormat, HarnessProfile, ModelFamily, SMALL_CONTEXT_WINDOW, compile_model_profile,
    is_frontier_model, tools_wait_up_to,
};
pub use parts::{
    AgentRun, HookSourceNow, RunAgent, RunSurfaceCall, SessionParts, StartDiagnostics, StartHooks,
    SurfaceCall,
};
pub use persistence::{SessionPersistence, is_persistent_event};
pub use questions::QuestionWaiters;
pub use session::{Sessions, create_session};
pub use state::phase_from_event;

/// Gives an event to everyone who listens to a session.
pub type Emit = Arc<dyn Fn(fl_events::Event) + Send + Sync>;
