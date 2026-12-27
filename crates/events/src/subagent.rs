//! Definitions of subagents and what their runs give back.

use fl_proto::str_enum;
use serde_json::Value;

use crate::approval::PermissionRule;
use crate::tool::ToolCall;
use crate::usage::Usage;

pub use fl_proto::subagents::{SubagentResult as SubagentRunResult, SubagentUsage};

/// Limits of one subagent.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SubagentBudget {
    pub max_turns: Option<u64>,
    pub max_tokens: Option<u64>,
    /// In USD.
    pub max_cost: Option<f64>,
    pub max_wall_clock_ms: Option<u64>,
}

str_enum!(SubagentSource { Builtin = "builtin", Definition = "definition" });

/// One kind of subagent.
#[derive(Debug, Clone, PartialEq)]
pub struct SubagentSpec {
    pub id: String,
    pub name: String,
    pub description: String,
    pub system_prompt: String,
    pub allowed_tools: Vec<String>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub permissions: Vec<PermissionRule>,
    pub budget: SubagentBudget,
    /// JSON schema of the structured result.
    pub result_schema: Value,
    /// Drops the fields that `result_schema` does not know instead of refusing the result.
    pub ignores_unknown_fields: bool,
    /// Runs in its own git worktree of the project.
    pub isolated: bool,
    pub source: Option<SubagentSource>,
    /// File of the definition.
    pub source_path: Option<String>,
}

/// What the run of a subagent ended with, before its result is read.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SubagentChildResult {
    pub text: String,
    pub usage: SubagentUsage,
    pub tool_calls: Vec<ToolCall>,
    /// Actual model turns, independent of the number of parallel tool calls.
    pub turns: Option<u64>,
    pub error: Option<String>,
}

impl From<&Usage> for SubagentUsage {
    fn from(usage: &Usage) -> Self {
        Self {
            input: usage.input as f64,
            output: usage.output as f64,
            cached: usage.cached as f64,
            cost: None,
            reasoning: usage.reasoning.map(|tokens| tokens as f64),
            cache_write: usage.cache_write.map(|tokens| tokens as f64),
        }
    }
}

impl From<&SubagentUsage> for Usage {
    fn from(usage: &SubagentUsage) -> Self {
        Self {
            input: usage.input as u64,
            output: usage.output as u64,
            cached: usage.cached as u64,
            reasoning: usage.reasoning.map(|tokens| tokens as u64),
            cache_write: usage.cache_write.map(|tokens| tokens as u64),
        }
    }
}
