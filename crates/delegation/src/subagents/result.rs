//! Reads the structured result of a subagent.

use fl_base::{Error, Result, json};
use fl_events::subagent::SubagentSpec;
use fl_proto::Issue;
use fl_proto::fresh_look::{FRESH_LOOK_AGENT, Opinion};
use serde_json::Value;

use super::schema::{complete, issues};

/// The result in the last answer of a subagent. The message of the error is meant for its model,
/// which gets one chance to repair the answer.
pub fn parse_subagent_result(spec: &SubagentSpec, text: &str) -> Result<Value> {
    let id = &spec.id;
    let mut value = json::parse(text).map_err(|_| {
        Error::invalid(format!(
            "Subagent \"{id}\" returned text that is not valid JSON."
        ))
    })?;
    complete(&spec.result_schema, &mut value, spec.ignores_unknown_fields);
    let mut found = issues(&spec.result_schema, &value)?;
    // The rule that a disagreement gives its reason cannot be said in the schema.
    if found.is_empty() && id == FRESH_LOOK_AGENT {
        found.extend(Opinion::parse(value.clone()).err());
    }
    if found.is_empty() {
        return Ok(value);
    }
    let found: Vec<String> = found.iter().map(Issue::to_string).collect();
    let text = format!(
        "Subagent \"{id}\" returned an invalid result: {}",
        found.join("; ")
    );
    Err(Error::invalid(text))
}
