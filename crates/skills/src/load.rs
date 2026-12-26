//! Reads the current text of a skill and words it for the model.

use std::path::Path;

use fl_base::fs::read_bounded;
use fl_base::hash::sha256_hex;
use fl_base::markdown::markdown_value;
use fl_base::{BoxFuture, Error, Result, json, strings, task};

use crate::builtin::read_builtin_skill_file;
use crate::resources::{MAX_SKILL_RESOURCES, list_skill_resources_for};
use crate::schema::{MAX_SKILL_BYTES, Skill, SkillSource, parse_skill_file};

/// A skill as it stands on disk now.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedSkill {
    pub skill: Skill,
    /// Author text exactly as written below the frontmatter.
    pub body: String,
    pub resources: Vec<String>,
    /// Changes with the file or its effective settings.
    pub revision: String,
}

fn text_of(skill: &Skill) -> Result<String> {
    let name = &skill.name;
    if skill.source == SkillSource::Builtin {
        return read_builtin_skill_file(name)
            .ok_or_else(|| Error::invalid(format!("Built-in skill \"{name}\" is unavailable")));
    }
    let file = Path::new(&skill.location);
    let cannot = |error: String| Error::invalid(format!("Cannot read skill \"{name}\": {error}"));
    let info = file.metadata().map_err(|error| cannot(error.to_string()))?;
    if !info.is_file() || info.len() > MAX_SKILL_BYTES {
        return Err(Error::invalid(format!(
            "Skill \"{name}\" is missing or exceeds {}KB",
            MAX_SKILL_BYTES / 1024
        )));
    }
    read_bounded(file, MAX_SKILL_BYTES)
        .map(strings::lossy)
        .map_err(|error| cannot(error.message))
}

pub(crate) fn load(skill: &Skill) -> Result<LoadedSkill> {
    let text = text_of(skill)?;
    let parsed = parse_skill_file(
        &text,
        &skill.location,
        &skill.directory,
        skill.source,
        skill.trust,
    );
    let (Some(current), Some(body)) = (parsed.skill, parsed.body) else {
        let first = parsed.diagnostics.first();
        let reason = first.map_or("unknown error", |d| &d.message);
        return Err(Error::invalid(format!(
            "Skill \"{}\" is no longer valid: {reason}",
            skill.name
        )));
    };
    if current.name != skill.name {
        return Err(Error::invalid(format!(
            "Skill \"{}\" changed its name to \"{}\"; restart the app",
            skill.name, current.name
        )));
    }
    let identity = json::stringify(&serde_json::to_value(skill)?);
    Ok(LoadedSkill {
        body,
        resources: list_skill_resources_for(skill, MAX_SKILL_RESOURCES),
        revision: sha256_hex(format!("{text}{identity}").as_bytes()),
        skill: current,
    })
}

pub(crate) fn text_revision(skill: &Skill) -> Option<String> {
    text_of(skill).ok().map(|text| sha256_hex(text.as_bytes()))
}

/// Reads the current file again, so an edited skill never runs from a stale copy.
pub fn load_skill(skill: &Skill) -> BoxFuture<'static, Result<LoadedSkill>> {
    let skill = skill.clone();
    task::blocking("skill load", Box::new(move || load(&skill)))
}

/// Changes only with the file itself, so it can key data shared between projects.
pub fn skill_text_revision(skill: &Skill) -> BoxFuture<'static, Option<String>> {
    let skill = skill.clone();
    let work = task::blocking(
        "skill revision",
        Box::new(move || Ok(text_revision(&skill))),
    );
    Box::pin(async move { work.await.ok().flatten() })
}

/// The instructions of a skill as the `skill` tool returns them.
pub fn skill_message(skill: &Skill, body: &str, resources: &[String]) -> String {
    let name = json::quote(&skill.name);
    let mut lines = vec![
        "# Skill instructions".to_owned(),
        String::new(),
        format!("- Name: {}", markdown_value(&skill.name)),
        format!("- Skill directory: {}", markdown_value(&skill.directory)),
        format!("- Trust: {}", markdown_value(skill.trust.as_str())),
    ];
    if let Some(version) = &skill.version {
        lines.push(format!("- Version: {}", markdown_value(version)));
    }
    if !skill.allowed().is_empty() {
        let tools: Vec<_> = skill.allowed().iter().map(|t| markdown_value(t)).collect();
        lines.push(format!("- Allowed tools: {}", tools.join(", ")));
        lines.push(format!(
            "- Deactivate when finished: `skill({{ name: {name}, action: \"deactivate\" }})`"
        ));
    }
    lines.extend(
        [
            "",
            "Relative paths in this skill are relative to the skill directory.",
            "",
            "## Instructions",
            "",
            body,
        ]
        .map(str::to_owned),
    );
    if !resources.is_empty() {
        lines.extend([String::new(), "## Resources".to_owned(), String::new()]);
        lines.push(format!(
            "Read any listed resource on demand with `skill({{ name: {name}, resource: \"<path>\" }})`."
        ));
        lines.push(String::new());
        lines.extend(
            resources
                .iter()
                .map(|path| format!("- Path: {}", markdown_value(path))),
        );
        if resources.len() >= MAX_SKILL_RESOURCES {
            lines.push(format!(
                "Resource list capped at {MAX_SKILL_RESOURCES} files."
            ));
        }
    }
    lines.join("\n")
}
