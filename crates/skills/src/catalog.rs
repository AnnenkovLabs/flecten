//! The list of skills in the system prompt, and the list of slash commands.

use std::collections::HashMap;

use fl_base::markdown::markdown_value;
use fl_base::strings::{is_space, one_line, shared_limit};
use fl_base::{prompt, utf16};
use fl_proto::skills::SkillTrust;
use serde::Serialize;

use crate::schema::{Skill, SkillSource};

/// Descriptions share this space. Every installed skill keeps its name in the catalog.
const DESCRIPTION_SPACE: usize = 24_000;
/// A shorter rest of a description says nothing, so the name stands alone.
const MIN_DESCRIPTION: usize = 24;

/// A skill as a slash command shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillCommand {
    pub name: String,
    pub description: String,
    pub source: SkillSource,
    pub trust: SkillTrust,
    pub allowed_tools: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub argument_hint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

/// The skills as commands, without their text.
pub fn list_skill_commands(skills: &[Skill]) -> Vec<SkillCommand> {
    let command = |skill: &Skill| SkillCommand {
        name: skill.name.clone(),
        description: skill.description.clone(),
        source: skill.source,
        trust: skill.trust,
        allowed_tools: skill.allowed().to_vec(),
        argument_hint: skill.argument_hint.clone(),
        version: skill.version.clone(),
    };
    skills.iter().map(command).collect()
}

fn render(skills: &[Skill], moments: Option<&HashMap<String, String>>, space: usize) -> String {
    let offered: Vec<&Skill> = skills
        .iter()
        .filter(|skill| skill.offered_to_model())
        .collect();
    if offered.is_empty() {
        return String::new();
    }
    let descriptions: Vec<String> = offered
        .iter()
        .map(|skill| {
            let moment = moments.and_then(|moments| moments.get(&skill.name));
            one_line(moment.unwrap_or(&skill.description))
        })
        .collect();
    let lengths: Vec<usize> = descriptions.iter().map(|text| utf16::len(text)).collect();
    let limit = shared_limit(&lengths, space);
    let lines = offered.iter().zip(&descriptions).map(|(skill, full)| {
        let description = match limit {
            Some(limit) if utf16::len(full) > limit => {
                if limit < MIN_DESCRIPTION {
                    String::new()
                } else {
                    let head = utf16::head(full, limit).trim_end_matches(is_space);
                    format!("{head}...")
                }
            }
            _ => full.clone(),
        };
        let mut line = format!("- {}", markdown_value(&skill.name));
        if !description.is_empty() {
            line = format!("{line}: {description}");
        }
        if !skill.allowed().is_empty() {
            let tools: Vec<_> = skill.allowed().iter().map(|t| markdown_value(t)).collect();
            line = format!("{line} (limits tools to {})", tools.join(", "));
        }
        line
    });
    let intro = prompt!("skills-catalog.md", trim);
    let mut text = vec![
        "# Available skills".to_owned(),
        String::new(),
        intro.into_owned(),
    ];
    if limit.is_some() {
        let note = prompt!("skills-catalog-shortened.md", trim);
        text.extend([String::new(), note.into_owned()]);
    }
    text.push(String::new());
    text.extend(lines);
    text.join("\n")
}

/// Skills the user does not trust cannot be loaded, and those only the user starts are not for the
/// model to choose, so neither is offered. Every other one is named, whatever the space, with the
/// moment to open it, or its author's description until that line is written.
pub fn render_skill_catalog(
    skills: &[Skill],
    moments: Option<&HashMap<String, String>>,
) -> Option<String> {
    Some(render(skills, moments, DESCRIPTION_SPACE)).filter(|text| !text.is_empty())
}

/// The catalog within `chars`, down to the bare names of all skills.
pub fn fit_skill_catalog(
    skills: &[Skill],
    moments: Option<&HashMap<String, String>>,
    chars: usize,
) -> String {
    let names = render(skills, moments, 0);
    // Each shortened description also takes its colon and ellipsis.
    let space = chars.saturating_sub(utf16::len(&names) + skills.len() * 5);
    render(skills, moments, space.min(DESCRIPTION_SPACE))
}
