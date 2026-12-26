//! The second opinion that Persistent mode asks for.

use serde::{Deserialize, Serialize};

use crate::check::{ensure, js_trim};
use crate::{Issue, Validate, parsed, str_enum};

/// Started by the harness itself, never through the `task` tool.
pub const FRESH_LOOK_AGENT: &str = "fresh-look";

str_enum!(Verdict { Agree = "agree", Disagree = "disagree" });

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Opinion {
    pub verdict: Verdict,
    pub reason: String,
}

impl Validate for Opinion {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        let ok = self.verdict == Verdict::Agree || !js_trim(&self.reason).is_empty();
        ensure(ok, path, "reason", "A disagreement needs its reason.")
    }
}

parsed!(Opinion);
