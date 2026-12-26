//! The tool limits of active skills.

use std::sync::Arc;

use fl_base::json;
use fl_ports::ToolContext;
use fl_proto::skills::SkillTrust;

use crate::activation::SkillActivations;
use crate::schema::Skill;

const HARNESS_CONTROL_TOOLS: [&str; 7] = [
    "skill",
    "tool_search",
    "worker",
    "context",
    "criterion",
    "ask_talker",
    "done",
];

/// The skills installed right now.
pub type SkillList = Arc<dyn Fn() -> Arc<Vec<Skill>> + Send + Sync>;

/// Why a tool may not be used in a session; `None` allows it.
pub type SkillAuthorize = Arc<dyn Fn(&str, &ToolContext) -> Option<String> + Send + Sync>;

/// Activated skill allowlists narrow the session's normal permissions; they never grant access.
/// Multiple restricted skills union their allowlists so disjoint skills do not deadlock a session,
/// while unrestricted skills never relax active restrictions.
pub fn skill_tool_policy(
    activations: SkillActivations,
    skills: Option<SkillList>,
) -> SkillAuthorize {
    Arc::new(move |tool: &str, context: &ToolContext| {
        check(&activations, skills.as_ref(), tool, &context.session_id)
    })
}

fn check(
    activations: &SkillActivations,
    skills: Option<&SkillList>,
    tool: &str,
    session_id: &str,
) -> Option<String> {
    if HARNESS_CONTROL_TOOLS.contains(&tool) {
        return None;
    }
    let active = activations.of(session_id);
    if active.is_empty() {
        return None;
    }
    let discovered = skills.map(|skills| skills());
    let mut restricted = Vec::new();
    let mut allowed: Vec<&str> = Vec::new();
    for activation in &active {
        let data = &activation.data;
        if let Some(discovered) = &discovered {
            let current = discovered.iter().find(|skill| skill.name == data.name);
            if current.is_none_or(|skill| skill.trust == SkillTrust::Untrusted) {
                let hint = match current {
                    Some(_) => format!(
                        "skill({{ name: {}, action: \"deactivate\" }})",
                        json::quote(&data.name)
                    ),
                    None => "skill({ action: \"deactivate\" })".to_owned(),
                };
                return Some(format!(
                    "Skill \"{}\" is no longer trusted. Deactivate it with {hint} or re-enable trust in settings.",
                    data.name
                ));
            }
        }
        if data.allowed_tools.is_empty() {
            continue;
        }
        restricted.push(data.name.as_str());
        for name in &data.allowed_tools {
            if !allowed.contains(&name.as_str()) {
                allowed.push(name);
            }
        }
    }
    if restricted.is_empty() || allowed.contains(&tool) {
        return None;
    }
    let list = allowed.join(", ");
    Some(match restricted.as_slice() {
        [only] => format!(
            "Skill \"{only}\" does not allow tool \"{tool}\". Allowed tools: {list}. Deactivate it with skill({{ name: {}, action: \"deactivate\" }}) when finished, or change its permissions in settings.",
            json::quote(only)
        ),
        _ => format!(
            "Active skills ({}) do not allow tool \"{tool}\". Allowed tools: {list}. Deactivate finished skills with skill({{ action: \"deactivate\" }}) before retrying.",
            restricted.join(", ")
        ),
    })
}
