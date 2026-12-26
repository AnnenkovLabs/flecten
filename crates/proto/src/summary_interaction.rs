//! What a generated HTML summary may send back.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::check::{ensure, join, len, trimmed};
use crate::{Issue, Validate, parsed};

pub const MAX_SUMMARY_INTERACTION_NAME: usize = 64;
pub const MAX_SUMMARY_INTERACTION_VALUE: usize = 256;
pub const MAX_SUMMARY_INTERACTION_DELAY_MS: u64 = 3_600_000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "when", rename_all = "kebab-case", deny_unknown_fields)]
pub enum SummaryInteractionDelivery {
    NextMessage {},
    AfterDelay {
        #[serde(rename = "delayMs")]
        delay_ms: u64,
    },
    AfterFirstInteraction {
        #[serde(rename = "delayMs")]
        delay_ms: u64,
    },
    OnAction {},
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum SummaryInteraction {
    Configure {
        delivery: SummaryInteractionDelivery,
    },
    /// `value` is a string, number, boolean or null.
    Capture {
        name: String,
        value: Value,
    },
    Trigger {},
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SummaryInteractionPacket {
    pub generation: u64,
    pub interaction: SummaryInteraction,
}

/// The `summary.interaction` command.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryInteractionCommand {
    pub session_id: String,
    pub summary_id: String,
    pub interaction: SummaryInteraction,
}

impl Validate for SummaryInteractionDelivery {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        match self {
            Self::AfterDelay { delay_ms } | Self::AfterFirstInteraction { delay_ms } => {
                let ok = (1..=MAX_SUMMARY_INTERACTION_DELAY_MS).contains(delay_ms);
                ensure(ok, path, "delayMs", "Expected a delay from 1 to 3600000")
            }
            _ => Ok(()),
        }
    }
}

impl Validate for SummaryInteraction {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        match self {
            Self::Configure { delivery } => delivery.validate(&join(path, "delivery")),
            Self::Capture { name, value } => {
                trimmed(name, 1, MAX_SUMMARY_INTERACTION_NAME, path, "name")?;
                ensure(
                    !value.is_array() && !value.is_object(),
                    path,
                    "value",
                    "Invalid input",
                )?;
                value.as_str().map_or(Ok(()), |text| {
                    len(text, 0, MAX_SUMMARY_INTERACTION_VALUE, path, "value")
                })
            }
            Self::Trigger {} => Ok(()),
        }
    }
}

impl Validate for SummaryInteractionPacket {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        self.interaction.validate(&join(path, "interaction"))
    }
}

parsed!(
    SummaryInteractionDelivery,
    SummaryInteraction,
    SummaryInteractionPacket
);
