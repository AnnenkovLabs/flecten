//! What stays the same while one compaction goes on, and the sizes measured against it.

use fl_base::error::codes;
use fl_base::{Error, Result};
use fl_context::CompactResult;
use fl_events::event::UsageSource;
use fl_events::{EventKind, UserMessage};
use fl_proto::compaction::CompactionReason;

use super::life::CompactionLife;
use crate::history::ChatHistory;
use crate::options::{CompactionOptions, CompactionResult};
use crate::sizes::{
    effective_working_set_limit, message_tokens, request_tokens, schema_tokens, text_tokens,
};

pub(super) struct Frame<'a> {
    pub history: &'a ChatHistory,
    pub options: &'a CompactionOptions,
    pub life: &'a CompactionLife,
    /// The tools that belong to the cached start of the request.
    tools_key: String,
    pub tool_tokens: u64,
    /// System prompt and tools: what no compaction can free.
    pub fixed: u64,
    /// What the conversation may fill.
    pub limit: u64,
    /// What the provider takes at most.
    pub api_limit: u64,
}

impl<'a> Frame<'a> {
    pub fn new(
        history: &'a ChatHistory,
        options: &'a CompactionOptions,
        life: &'a CompactionLife,
    ) -> Result<Self> {
        // Loading a waiting tool adds to the request; it does not change what is cached.
        let mut own = options.tools.static_specs();
        own.retain(|tool| !tool.name.starts_with("mcp_"));
        let tools_key = serde_json::to_string(&own)?;
        history.check_prefix(&options.system, &tools_key)?;
        let limits = &options.limits;
        let limit =
            effective_working_set_limit(limits.window, limits.reserve, limits.working_set_tokens);
        let tool_tokens = schema_tokens(&options.tools.specs());
        let fixed = text_tokens(&options.system) + tool_tokens;
        if limit <= fixed {
            return Err(Error::new(
                codes::CONTEXT_OVERFLOW,
                "Role working set cannot fit its system prompt and tool schemas",
            ));
        }
        Ok(Self {
            history,
            options,
            life,
            tools_key,
            tool_tokens,
            fixed,
            limit,
            api_limit: limits.window.saturating_sub(limits.reserve),
        })
    }

    /// The request as it is now, estimated by its characters.
    pub fn by_characters(&self) -> u64 {
        request_tokens(
            &self.options.system,
            &self.history.messages(),
            self.tool_tokens,
        )
    }

    /// Measures again after the history was shortened.
    pub fn measure_again(&self) -> Result<u64> {
        self.history
            .restart_prefix(&self.options.system, &self.tools_key)?;
        Ok(self.by_characters())
    }

    /// Size of the request an outcome would make.
    pub fn size_with(&self, outcome: &CompactResult) -> u64 {
        let summary = outcome.summary.as_ref().map_or(0, |summary| {
            let turn = UserMessage {
                content: summary.clone(),
                ..UserMessage::default()
            };
            message_tokens(&[turn.into()])
        });
        summary + message_tokens(&outcome.messages) + self.fixed
    }

    fn result(
        &self,
        compacted: bool,
        used: u64,
        reason: Option<CompactionReason>,
    ) -> CompactionResult {
        (self.options.emit)(EventKind::ContextUsage {
            used,
            window: self.options.limits.window,
            reserve: self.options.limits.reserve,
            source: UsageSource::Estimate,
        });
        CompactionResult {
            compacted,
            used,
            reason,
        }
    }

    /// Ends without a change.
    pub fn unchanged(&self, used: u64, reason: Option<CompactionReason>) -> CompactionResult {
        self.result(false, used, reason)
    }

    /// Ends with a shorter history.
    pub fn compacted(&self, used: u64) -> CompactionResult {
        self.result(true, used, None)
    }
}
