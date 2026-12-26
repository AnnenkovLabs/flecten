//! Error codes that callers in other crates branch on, beside those of `fl_base::codes`.

use fl_base::Code;

/// Too many runs go on (`sessions.maxConcurrent`); waiting helps.
pub const TASK_LIMIT: Code = Code::new("task_limit");
/// No window answered an action for the interface.
pub const NO_WINDOW: Code = Code::new("no_window");
/// The app runs without a window or a command server.
pub const NOT_ATTACHED: Code = Code::new("not_attached");
/// Abort reason of a run that its time limit ended.
pub const BUDGET: Code = Code::new(crate::BUDGET_ABORT);
/// Abort reason of a run that the user stopped.
pub const STOPPED: Code = Code::new("stopped");
/// A module offers no such service, or one that does not fit.
pub const SERVICE: Code = Code::new("service");
/// The system cannot confine a process as the settings ask.
pub const SANDBOX_UNSUPPORTED: Code = Code::new("sandbox_unsupported");

/// Codes of `Checkpoints`.
pub mod checkpoint {
    use fl_base::Code;

    pub const INVALID_ID: Code = Code::new("invalid_id");
    pub const INVALID_PATH: Code = Code::new("invalid_path");
    pub const INVALID_OPTIONS: Code = Code::new("invalid_options");
    pub const SYMLINK: Code = Code::new("symlink");
    pub const NOT_A_FILE: Code = Code::new("not_a_file");
    pub const MANIFEST_MISSING: Code = Code::new("manifest_missing");
    pub const MANIFEST_INVALID: Code = Code::new("manifest_invalid");
    pub const OBJECT_MISSING: Code = Code::new("object_missing");
    /// The step that made the checkpoint has not ended.
    pub const NOT_FINALIZED: Code = Code::new("not_finalized");
}
