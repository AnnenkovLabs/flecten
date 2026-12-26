//! What a journal entry records, so the window can say it in the person's language.

use fl_proto::str_enum;

str_enum!(LinesAct {
    ThreadCreated = "thread.created", ThreadUpdated = "thread.updated", ThreadDone = "thread.done",
    ThreadCancelled = "thread.cancelled", ThreadHanded = "thread.handed",
    WatchCreated = "watch.created", WatchUpdated = "watch.updated", WatchDeleted = "watch.deleted",
    WatchPaused = "watch.paused", WatchResumed = "watch.resumed", WatchExpired = "watch.expired",
    TaskApproved = "task.approved", TaskFinished = "task.finished", TaskFailed = "task.failed",
    TaskInterrupted = "task.interrupted", TaskAsked = "task.asked",
    SandboxApplied = "sandbox.applied", DesktopAsked = "desktop.asked",
    PersonAllowed = "person.allowed", PersonDenied = "person.denied",
    PersonAnswered = "person.answered", PersonDone = "person.done",
    PersonCancelled = "person.cancelled", Undone = "undone",
});

/// The reason of an entry whose wake check broke; the line is woken to be safe.
pub const LINES_GATE_FAILED: &str = "gate failed";
