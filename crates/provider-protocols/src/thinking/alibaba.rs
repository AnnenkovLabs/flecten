//! How Alibaba takes a reasoning level: a switch, with an effort or a budget by the model.

use fl_config::ReasoningMode;
use fl_proto::reasoning_effort::ReasoningEffort;
use serde_json::{Value, json};

use super::chat::{Dialect, HIGH_MAX, LOW_MEDIUM_XHIGH};
use super::models::{is_alibaba_with_budget, is_alibaba_with_levels, is_fixed_alibaba};
use super::{budget_of, has_any};
use crate::fields::object;

const BUDGET_CEILING: u64 = 64_000;

impl Dialect<'_> {
    /// Alibaba takes any budget below the answer limit.
    fn alibaba_budget(&self, level: ReasoningEffort, configured: Option<u64>) -> Option<u64> {
        let target = configured
            .unwrap_or_else(|| budget_of(level))
            .min(BUDGET_CEILING);
        Some(target.min(self.max_tokens.saturating_sub(1))).filter(|budget| *budget > 0)
    }

    /// The fields of Alibaba.
    pub(super) fn enable_thinking(&self) -> Value {
        let id = self.id.as_str();
        let Some(level) = self.level else {
            let is_fixed = is_fixed_alibaba(id) && !self.has_levels();
            return if is_fixed {
                json!({})
            } else {
                json!({ "enable_thinking": false })
            };
        };
        let mut fields = object(json!({ "enable_thinking": true }));
        if self.preserves_qwen() {
            fields.insert("preserve_thinking".into(), true.into());
        }
        let configured = self.model.and_then(|model| model.reasoning_budget);
        let mode = self.mode();
        let has_levels =
            mode == Some(ReasoningMode::Effort) || self.has_levels() || is_alibaba_with_levels(id);
        let budget = if mode == Some(ReasoningMode::Budget) || configured.is_some() {
            self.alibaba_budget(level, configured)
        } else if has_levels {
            let is_hosted = has_any(id, &["glm", "deepseek"]);
            let fallback: &[_] = if is_hosted {
                &HIGH_MAX
            } else {
                &LOW_MEDIUM_XHIGH
            };
            fields.insert(
                "reasoning_effort".into(),
                json!(self.nearest(level, fallback)),
            );
            None
        } else if mode != Some(ReasoningMode::Toggle) && is_alibaba_with_budget(id) {
            self.alibaba_budget(level, None)
        } else {
            None
        };
        if let Some(budget) = budget {
            fields.insert("thinking_budget".into(), budget.into());
        }
        Value::Object(fields)
    }
}
