//! The hook events: one catalog for config validation, runtime capabilities and the editor.

use crate::str_enum;

str_enum!(HookName {
    SessionStart = "sessionStart",
    UserPromptSubmit = "userPromptSubmit",
    PreToolUse = "preToolUse",
    PostToolUse = "postToolUse",
    PostToolUseFailure = "postToolUseFailure",
    Stop = "stop",
    SessionEnd = "sessionEnd",
    Permission = "permission",
    Compact = "compact",
    PostCompact = "postCompact",
    Notification = "notification",
    Subagent = "subagent",
    ToolBatch = "toolBatch",
});

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HookEventInfo {
    pub label: &'static str,
    pub description: &'static str,
    pub blocking: bool,
    pub fields: &'static [&'static str],
}

impl HookName {
    pub fn info(self) -> HookEventInfo {
        let (label, description, blocking, fields): (_, _, _, &'static [&'static str]) = match self
        {
            HookName::SessionStart => (
                "Session start",
                "Before each run in this session.",
                true,
                &[],
            ),
            HookName::UserPromptSubmit => (
                "Send message",
                "Before a user message reaches the model.",
                true,
                &[],
            ),
            HookName::PreToolUse => (
                "Before tool use",
                "Before a tool runs. A denial prevents execution.",
                true,
                &["tool", "path", "command"],
            ),
            HookName::PostToolUse => (
                "After tool use",
                "After a tool returns, including failed calls.",
                false,
                &["tool", "path", "command"],
            ),
            HookName::PostToolUseFailure => (
                "After tool failure",
                "After a tool call fails with an error.",
                false,
                &["tool", "path", "command"],
            ),
            HookName::Stop => (
                "Stop",
                "After a run completes, except cancellation or error.",
                false,
                &[],
            ),
            HookName::SessionEnd => (
                "Session end",
                "After each run, including cancellation or error.",
                false,
                &[],
            ),
            HookName::Permission => (
                "Permission check",
                "Before enforcing a tool permission decision. A hook can deny but cannot grant access.",
                true,
                &["tool", "path", "command"],
            ),
            HookName::Compact => (
                "Context compaction",
                "After a summary is generated, before it replaces context.",
                true,
                &[],
            ),
            HookName::PostCompact => (
                "After context compaction",
                "After compacted context replaces history, with tokensBefore and tokensAfter.",
                false,
                &[],
            ),
            HookName::Notification => (
                "Notification",
                "When the session emits a notification.",
                false,
                &[],
            ),
            HookName::Subagent => (
                "Subagent",
                "When a subagent starts or finishes. Only the start can be blocked.",
                true,
                &["tool"],
            ),
            HookName::ToolBatch => (
                "Tool batch",
                "Before a group of tools runs. Conditions match one tool in the group.",
                true,
                &["tool", "path", "command"],
            ),
        };
        HookEventInfo {
            label,
            description,
            blocking,
            fields,
        }
    }
}

/// Whether a hook on this event can deny.
pub fn hook_can_block(event: HookName) -> bool {
    event.info().blocking
}
