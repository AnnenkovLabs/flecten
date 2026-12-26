//! The cost of a description that a second model wrote for an image.

use std::fmt;

use crate::usage::{Usage, UsagePrice};

#[derive(Clone)]
pub struct VisionUsage {
    pub usage: Usage,
    /// False when the provider told no usage.
    pub reported: bool,
    pub provider: String,
    pub model: String,
    pub price: UsagePrice,
    pub duration_ms: f64,
}

impl fmt::Debug for VisionUsage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VisionUsage")
            .field("usage", &self.usage)
            .field("provider", &self.provider)
            .field("model", &self.model)
            .finish_non_exhaustive()
    }
}
