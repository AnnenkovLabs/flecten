//! What a call of the `skill` tool does.

use std::sync::Arc;

use fl_base::markdown::markdown_value;
use fl_base::{Abort, Result, json};
use fl_events::ToolResult;
use fl_ports::ToolContext;
use fl_proto::skills::SkillTrust;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::activation::{CachedActivation, SkillActivationData, SkillActivations};
use crate::load::{load_skill, skill_message};
use crate::resources::read_skill_resource;
use crate::schema::Skill;
use crate::tool::SkillFinder;

#[derive(Debug, Default, Deserialize)]
pub(crate) struct Args {
    pub(crate) name: Option<String>,
    pub(crate) need: Option<String>,
    pub(crate) action: Option<Action>,
    pub(crate) resource: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Action {
    Activate,
    Deactivate,
}

#[derive(Serialize)]
struct ActivationResult<'a> {
    kind: &'static str,
    #[serde(flatten)]
    data: &'a SkillActivationData,
    reused: bool,
}

fn result(output: String, data: Value) -> ToolResult {
    ToolResult {
        data: Some(data),
        ..ToolResult::ok(output)
    }
}

fn failure(error: String) -> ToolResult {
    ToolResult {
        error: Some(error),
        ..ToolResult::default()
    }
}

fn already_active(data: &SkillActivationData) -> String {
    let name = json::quote(&data.name);
    let mut lines = vec![format!(
        "Skill \"{}\" is already active in this session (unchanged since last load). Follow the previously loaded instructions.",
        data.name
    )];
    if !data.allowed_tools.is_empty() {
        lines.push(format!(
            "Allowed tools: {}. Deactivate with `skill({{ name: {name}, action: \"deactivate\" }})` when finished.",
            data.allowed_tools.join(", ")
        ));
    }
    if !data.resources.is_empty() {
        lines.push(format!(
            "Resources remain readable via `skill({{ name: {name}, resource: \"<path>\" }})`."
        ));
    }
    lines.join("\n")
}

#[derive(Clone)]
pub(crate) struct Call {
    pub(crate) skills: Arc<Vec<Skill>>,
    pub(crate) activations: SkillActivations,
    pub(crate) find: Option<SkillFinder>,
}

impl Call {
    async fn resource(&self, skill: &Skill, path: &str, session_id: &str) -> ToolResult {
        let name = &skill.name;
        if !skill.allowed().is_empty() && self.activations.get(session_id, name).is_none() {
            return failure(format!(
                "Activate skill \"{name}\" with skill({{ name: {} }}) before reading its resources.",
                json::quote(name)
            ));
        }
        let resource = match read_skill_resource(skill, path).await {
            Ok(resource) => resource,
            Err(error) => {
                return failure(format!(
                    "Cannot read resource \"{path}\" in skill \"{name}\": {error}"
                ));
            }
        };
        let note = if resource.truncated {
            "- Note: content truncated to 256 KiB.\n"
        } else {
            ""
        };
        let output = format!(
            "# Skill resource\n\n- Skill: {}\n- Path: {}\n{note}{}",
            markdown_value(name),
            markdown_value(&resource.path),
            resource.text
        );
        let data = json!({
            "kind": "skill-resource",
            "name": name,
            "path": resource.path,
            "truncated": resource.truncated,
        });
        result(output, data)
    }

    fn deactivate(&self, args: &Args, session_id: &str) -> ToolResult {
        if args.resource.is_some() {
            return failure("Cannot combine \"resource\" with action \"deactivate\".".into());
        }
        let data = |names: &[String], all: bool| json!({ "kind": "skill-deactivate", "names": names, "all": all });
        let Some(name) = &args.name else {
            let removed = self.activations.clear(session_id);
            let output = if removed.is_empty() {
                "No skills are currently active.".to_owned()
            } else {
                format!(
                    "Deactivated all active skills: {}. Skill tool restrictions are cleared.",
                    removed.join(", ")
                )
            };
            return result(output, data(&removed, true));
        };
        if self.activations.release(session_id, name) {
            let remaining = self.activations.names(session_id);
            let suffix = if remaining.is_empty() {
                " No skills remain active.".to_owned()
            } else {
                format!(" Still active: {}.", remaining.join(", "))
            };
            let output = format!("Deactivated skill \"{name}\".{suffix}");
            return result(output, data(std::slice::from_ref(name), false));
        }
        let active = self.activations.names(session_id);
        let suffix = if active.is_empty() {
            String::new()
        } else {
            format!(" Active skills: {}.", active.join(", "))
        };
        let output = format!("Skill \"{name}\" is not currently active.{suffix}");
        result(output, data(&[], false))
    }

    /// A separate request compares the need with every installed skill and returns the matches.
    async fn need(&self, need: String, session_id: &str, signal: Abort) -> Result<ToolResult> {
        let Some(find) = &self.find else {
            return Ok(failure(
                "Search by need is unavailable here. Load a skill by name.".into(),
            ));
        };
        let found = find(session_id.to_owned(), need, signal.clone()).await;
        Ok(match found {
            Ok(found) => {
                let (output, references) = match found {
                    Some(found) => (found.text, found.references),
                    None => (
                        "No installed skill covers this need. Continue with your own approach."
                            .to_owned(),
                        Vec::new(),
                    ),
                };
                result(
                    output,
                    json!({ "kind": "skill-need", "references": references }),
                )
            }
            Err(error) => {
                signal.check()?;
                failure(format!(
                    "Skill search failed: {error}. Load a skill by name or continue without one."
                ))
            }
        })
    }

    pub(crate) async fn run(self, args: Args, context: ToolContext) -> Result<ToolResult> {
        let session_id = context.session_id.as_ref();
        if let Some(need) = args.need {
            return self.need(need, session_id, context.signal.clone()).await;
        }
        if args.action == Some(Action::Deactivate) {
            return Ok(self.deactivate(&args, session_id));
        }
        let Some(name) = args.name.as_deref().filter(|name| !name.is_empty()) else {
            return Ok(failure(
                "Skill \"name\" is required to activate a skill or read a resource.".into(),
            ));
        };
        let Some(skill) = self.skills.iter().find(|skill| skill.name == name) else {
            return Ok(failure(format!("Unknown skill: {name}")));
        };
        if skill.trust == SkillTrust::Untrusted {
            let error = format!(
                "Skill \"{name}\" is not trusted. Enable trust in skill settings before loading its instructions."
            );
            return Ok(ToolResult {
                data: Some(json!({ "kind": "permission" })),
                ..failure(error)
            });
        }
        if let Some(path) = &args.resource {
            return Ok(self.resource(skill, path, session_id).await);
        }
        let loaded = match load_skill(skill).await {
            Ok(loaded) => loaded,
            Err(error) => return Ok(failure(error.message)),
        };
        // An entry the harness added has no tool limit, so asking for the skill activates it anew.
        let existing = self.activations.get(session_id, name);
        let existing = existing.filter(|e| !e.by_harness && e.revision == loaded.revision);
        if let Some(existing) = existing {
            let data = ActivationResult {
                kind: "skill",
                data: &existing.data,
                reused: true,
            };
            let data = serde_json::to_value(data)?;
            return Ok(result(already_active(&existing.data), data));
        }
        let data = SkillActivationData::of(&loaded.skill, loaded.resources.clone());
        self.activations.activate(
            session_id,
            CachedActivation {
                revision: loaded.revision,
                delivered: false,
                by_harness: false,
                call_id: context.call_id.clone(),
                data: data.clone(),
            },
        );
        let output = skill_message(&loaded.skill, &loaded.body, &loaded.resources);
        let data = ActivationResult {
            kind: "skill",
            data: &data,
            reused: false,
        };
        Ok(result(output, serde_json::to_value(data)?))
    }
}
