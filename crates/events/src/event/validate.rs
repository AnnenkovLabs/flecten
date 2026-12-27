use fl_proto::check::{ensure, join, len};
use fl_proto::modules::check_module_references;
use fl_proto::skills::check_skill_references;
use fl_proto::{Issue, Validate, parsed};

use super::{ContextCompacted, Event, EventKind, NoticeApplied, SessionStarted, SteerApplied};
use crate::attachment::check_attachments;
use crate::context_reference::check_context_references;
use crate::memory_command::check_memory_references;
use crate::message_time::{check_time, check_voice_share};

impl Validate for Event {
    /// Checks what the shape alone does not say. Needed for an event from outside this process: the
    /// ids of its attachments name files.
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        let nested = matches!(&self.kind, EventKind::WorkerEvent { event } if matches!(event.kind, EventKind::WorkerEvent { .. }));
        ensure(!nested, path, "event.type", "Invalid input")?;
        if matches!(self.kind, EventKind::ModelSelected(_)) {
            len(&self.session_id, 1, usize::MAX, path, "sessionId")?;
        }
        self.kind.validate(path)
    }
}

parsed!(Event);

impl Validate for EventKind {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        match self {
            EventKind::SubagentUpdate { update } => update.validate(&join(path, "update")),
            EventKind::TaskProgress { progress } => progress.validate(&join(path, "progress")),
            EventKind::ProviderResponse { response } => response.validate(&join(path, "response")),
            EventKind::HistoryEdited {
                branch_id,
                parent_branch_id,
                message_id,
                target_sequence,
            } => {
                len(branch_id, 1, usize::MAX, path, "branchId")?;
                len(parent_branch_id, 1, usize::MAX, path, "parentBranchId")?;
                len(message_id, 1, usize::MAX, path, "messageId")?;
                ensure(
                    *target_sequence > 0,
                    path,
                    "targetSequence",
                    "Expected a positive number",
                )
            }
            EventKind::HistorySelected { branch_id } => {
                len(branch_id, 1, usize::MAX, path, "branchId")
            }
            EventKind::ModelSelected(choice) => choice.validate(path),
            EventKind::WorkerAcceptance { acceptance } => {
                acceptance.validate(&join(path, "acceptance"))
            }
            EventKind::TwinActivity { activity } => activity.validate(&join(path, "activity")),
            EventKind::MemoryContext(memory) => {
                check_memory_references(&memory.references, &join(path, "references"))
            }
            EventKind::SessionState { state } => state.validate(&join(path, "state")),
            EventKind::SessionStarted(started) => started.validate(path),
            EventKind::ToolOutput { image, .. } => image
                .as_deref_mut()
                .map_or(Ok(()), |image| image.validate(&join(path, "image"))),
            EventKind::ToolFinished { result, .. } => result.validate(&join(path, "result")),
            EventKind::SteerApplied(steer) => steer.validate(path),
            EventKind::NoticeApplied(notice) => notice.validate(path),
            EventKind::ContextCompacted(compacted) => compacted.validate(path),
            EventKind::HookFinished { hook } => hook.validate(&join(path, "hook")),
            EventKind::ApprovalResolved { session_grant, .. } => session_grant
                .as_deref_mut()
                .map_or(Ok(()), |grant| grant.validate(&join(path, "sessionGrant"))),
            EventKind::QuestionRequested { question } => question.validate(&join(path, "question")),
            EventKind::QuestionResolved { resolution } => {
                resolution.validate(&join(path, "resolution"))
            }
            EventKind::SubagentStarted { subagent } => subagent.validate(&join(path, "subagent")),
            EventKind::SubagentEvent { event, .. } | EventKind::WorkerEvent { event } => {
                event.validate(&join(path, "event"))
            }
            _ => Ok(()),
        }
    }
}

impl Validate for SessionStarted {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        check_time(self.time.as_ref(), path)?;
        check_attachments(
            self.attachments.as_deref(),
            path,
            "attachments",
            crate::attachment::MAX_ATTACHMENT_FILES,
        )?;
        self.attachment_snapshot
            .validate(&join(path, "attachmentSnapshot"))?;
        check_context_references(
            self.contexts.as_deref().unwrap_or_default(),
            &join(path, "contexts"),
        )?;
        check_voice_share(self.voice_share, path)?;
        self.started_by.validate(&join(path, "startedBy"))
    }
}

impl Validate for SteerApplied {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        check_time(self.time.as_ref(), path)?;
        check_attachments(
            self.attachments.as_deref(),
            path,
            "attachments",
            crate::attachment::MAX_ATTACHMENT_FILES,
        )?;
        self.attachment_snapshot
            .validate(&join(path, "attachmentSnapshot"))?;
        check_context_references(
            self.contexts.as_deref().unwrap_or_default(),
            &join(path, "contexts"),
        )?;
        check_voice_share(self.voice_share, path)
    }
}

impl Validate for NoticeApplied {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        if let Some(references) = &mut self.module_references {
            check_module_references(references, &join(path, "moduleReferences"))?;
        }
        if let Some(references) = &mut self.skill_references {
            check_skill_references(references, &join(path, "skillReferences"))?;
        }
        check_attachments(
            self.attachments.as_deref(),
            path,
            "attachments",
            if self.media_of.is_some() {
                crate::attachment::MAX_VIDEO_FILES
            } else {
                crate::attachment::MAX_TOOL_FILES
            },
        )?;
        self.attachment_snapshot
            .validate(&join(path, "attachmentSnapshot"))
    }
}

impl Validate for ContextCompacted {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        self.context_summary
            .validate(&join(path, "contextSummary"))?;
        ensure(
            self.sent_at.is_none_or(|at| at >= 0),
            path,
            "sentAt",
            "Expected a time",
        )
    }
}
