//! What goes into the model's window: estimates, budgets, compaction, instructions and terms.

pub mod compactor;
pub mod delivery;
pub mod dictionary;
pub mod history;
pub mod instructions;
pub mod page_state;
pub mod prompt_budget;
pub mod tokenizer;
pub mod tool_budget;
pub mod types;

mod prefix;
mod prune;

pub use compactor::{compact_messages, page_start_index};
pub use history::{
    append_stamp, apply_context_rewind, last_effort, summarized_memory, tool_content, tool_message,
    wrap_untrusted,
};
pub use instructions::{
    InstructionBundle, InstructionConflict, InstructionKind, InstructionLocations,
    InstructionSource, ParsedRuleFile, default_instruction_locations, load_instructions,
    parse_rule_frontmatter,
};
pub use page_state::{PageState, page_state, published_page_result};
pub use prefix::{assert_stable_prefix, prefix_hash};
pub use prompt_budget::{
    DEFAULT_PROMPT_BUDGET_TOKENS, PromptBudgetPart, PromptBudgetResult, PromptBudgetSectionResult,
    SystemParts, prompt_budget, split_system_parts,
};
pub use tokenizer::{estimate_messages, estimate_tokens};
pub use tool_budget::{
    ToolOutputBudget, ToolOutputBudgetInput, ToolOutputClass, effective_working_set_limit,
    tool_output_budget, tool_output_class,
};
pub use types::*;
