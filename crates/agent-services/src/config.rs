//! The limits of a session as the settings give them.

use std::sync::Arc;
use std::time::Duration;

use fl_config::{HarnessConfig, cost_of, model_context, model_of};
use fl_events::UsagePrice;
use fl_ports::{BudgetLimits, ContextLimits, LoopLimits, ToolLimits};
use fl_proto::hooks::{HookName, HooksConfig};

/// The limits of every run.
pub fn run_budgets(config: &HarnessConfig) -> BudgetLimits {
    BudgetLimits {
        max_tokens: config.budgets.max_tokens,
        max_cost_usd: config.budgets.max_cost_usd,
        max_wall_clock_ms: config.budgets.max_wall_clock_ms,
    }
}

/// Price of a usage with the active model and variant; nothing when the model has no price.
pub fn usage_price(config: &HarnessConfig) -> UsagePrice {
    let model = model_of(config, &config.provider, &config.model).cloned();
    let variant = config.variant.clone();
    Arc::new(move |usage| cost_of(usage, model.as_ref(), variant.as_deref()))
}

/// How long a tool call waits for an answer; a headless command line refuses at once.
pub fn approval_timeout(config: &HarnessConfig) -> Duration {
    if fl_base::env::text("FLECTEN_CLI_HEADLESS").as_deref() == Some("1") {
        return Duration::ZERO;
    }
    Duration::from_millis(config.permissions.approval_timeout_ms)
}

/// The limits of one tool call.
pub fn tool_limits(config: &HarnessConfig) -> ToolLimits {
    let size = |value: u64| usize::try_from(value).unwrap_or(usize::MAX);
    ToolLimits {
        max_output_bytes: size(config.tools.max_output_bytes),
        max_output_lines: size(config.tools.max_output_lines),
        bash_timeout: Duration::from_millis(config.tools.bash_timeout_ms),
        read_limit_lines: size(config.tools.read_limit_lines),
    }
}

/// How much of the window of the model a session uses.
pub fn context_limits(config: &HarnessConfig) -> ContextLimits {
    let context = model_context(config);
    ContextLimits {
        window: context.window,
        reserve: context.reserve,
        working_set_tokens: context.working_set_tokens,
    }
}

/// How the loop runs.
pub fn loop_limits(config: &HarnessConfig) -> LoopLimits {
    let count = |value: u64| u32::try_from(value).unwrap_or(u32::MAX);
    LoopLimits {
        max_turns: count(config.loop_.max_turns),
        continuations: count(config.loop_.continuations),
        parallel_tools: config.loop_.parallel_tools,
        step_reflection: config.loop_.step_reflection.unwrap_or(true),
        reasoning_sandwich: config.loop_.reasoning_sandwich.unwrap_or(false),
    }
}

/// Whether at least one hook rule is configured.
pub fn has_configured_hooks(hooks: &HooksConfig) -> bool {
    HookName::ALL
        .iter()
        .any(|&event| !hooks.get(event).is_empty())
}
