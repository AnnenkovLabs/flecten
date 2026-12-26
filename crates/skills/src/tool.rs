//! The `skill` tool: load, search, read a resource, release.

use std::sync::Arc;

use fl_base::{Abort, BoxFuture, Result, schema, strings};
use fl_events::ToolResult;
use fl_ports::{ArgumentIssue, ArgumentStep, SkillDelivery, Tool, ToolContext, ToolSpec};
use serde_json::{Value, json};

use crate::activation::SkillActivations;
use crate::schema::Skill;
use crate::tool_run::Call;

/// Finds skills for a need: session, need, and the signal that ends the search.
pub type SkillFinder = Arc<
    dyn Fn(String, String, Abort) -> BoxFuture<'static, Result<Option<SkillDelivery>>>
        + Send
        + Sync,
>;

struct SkillTool {
    spec: ToolSpec,
    skills: Arc<Vec<Skill>>,
    activations: SkillActivations,
    find: Option<SkillFinder>,
}

fn issue(key: &str, message: &str) -> ArgumentIssue {
    ArgumentIssue {
        path: vec![ArgumentStep::Key(key.into())],
        message: message.into(),
        unknown_keys: Vec::new(),
    }
}

impl Tool for SkillTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn refine(&self, mut args: Value) -> Result<Value, Vec<ArgumentIssue>> {
        if let Some(Value::String(need)) = args.get_mut("need") {
            *need = strings::trim(need).to_owned();
            if need.is_empty() {
                let message = "Too small: expected string to have >=1 characters";
                return Err(vec![issue("need", message)]);
            }
        }
        let has = |key: &str| args.get(key).is_some();
        let named = args.get("name").and_then(Value::as_str).is_some();
        let deactivate = args.get("action").and_then(Value::as_str) == Some("deactivate");
        let mut issues = Vec::new();
        if has("need") {
            if has("name") || has("action") || has("resource") {
                let message = "Use need alone, without name, action or resource.";
                issues.push(issue("need", message));
            }
        } else {
            if !deactivate && !named {
                issues.push(issue("name", "Specify a skill to activate or read."));
            }
            if deactivate && has("resource") {
                issues.push(issue(
                    "resource",
                    "Omit resource when deactivating a skill.",
                ));
            }
        }
        if issues.is_empty() {
            Ok(args)
        } else {
            Err(issues)
        }
    }

    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        let call = Call {
            skills: self.skills.clone(),
            activations: self.activations.clone(),
            find: self.find.clone(),
        };
        Box::pin(async move { call.run(fl_base::json::read(args)?, context).await })
    }
}

/// The `skill` tool over the installed skills; none without skills.
pub fn create_skill_tool(
    skills: Arc<Vec<Skill>>,
    activations: SkillActivations,
    find: Option<SkillFinder>,
) -> Option<Arc<dyn Tool>> {
    if skills.is_empty() {
        return None;
    }
    let mut spec = ToolSpec::parse(&schema!("tools/skill.json")).ok()?;
    let mut names: Vec<&str> = Vec::new();
    for skill in skills.iter() {
        if !names.contains(&skill.name.as_str()) {
            names.push(&skill.name);
        }
    }
    let name = spec
        .parameters
        .get_mut("properties")
        .and_then(|properties| properties.get_mut("name"))
        .and_then(Value::as_object_mut)?;
    name.insert("enum".into(), json!(names));
    Some(Arc::new(SkillTool {
        spec,
        skills,
        activations,
        find,
    }))
}
