//! What model requests used, and what that costs.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::number::{count, opt_count};

/// Tokens of one or more model requests.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    #[serde(deserialize_with = "count")]
    pub input: u64,
    #[serde(deserialize_with = "count")]
    pub output: u64,
    #[serde(deserialize_with = "count")]
    pub cached: u64,
    #[serde(
        default,
        deserialize_with = "opt_count",
        skip_serializing_if = "Option::is_none"
    )]
    pub reasoning: Option<u64>,
    #[serde(
        default,
        deserialize_with = "opt_count",
        skip_serializing_if = "Option::is_none"
    )]
    pub cache_write: Option<u64>,
}

impl Usage {
    /// The sum. `reasoning` stays absent while it is zero, `cache_write` while neither side has it.
    pub fn add(&self, other: &Usage) -> Usage {
        let sum = |a: Option<u64>, b: Option<u64>| a.unwrap_or(0).saturating_add(b.unwrap_or(0));
        let reasoning = sum(self.reasoning, other.reasoning);
        let has_cache_write = self.cache_write.or(other.cache_write).is_some();
        Usage {
            input: self.input.saturating_add(other.input),
            output: self.output.saturating_add(other.output),
            cached: self.cached.saturating_add(other.cached),
            reasoning: (reasoning > 0).then_some(reasoning),
            cache_write: has_cache_write.then(|| sum(self.cache_write, other.cache_write)),
        }
    }
}

/// Price of a usage in USD, or nothing when the model has no price.
pub type UsagePrice = Arc<dyn Fn(&Usage) -> Option<f64> + Send + Sync>;
