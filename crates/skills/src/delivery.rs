//! The message that adds chosen skills to a conversation.

use fl_base::markdown::markdown_value;
use fl_base::{json, prompt};
use fl_context::{PROFILE_4, estimate_tokens};
use fl_proto::skills::SkillReference;

use crate::load::LoadedSkill;
use crate::scout::SkillPick;

/// A chosen skill with its current text.
#[derive(Debug, Clone)]
pub struct ReadySkill {
    pub pick: SkillPick,
    pub loaded: LoadedSkill,
}

/// The message, and which of the skills are in it and which are only named.
#[derive(Debug)]
pub struct RenderedDelivery {
    pub text: Option<String>,
    pub included: Vec<ReadySkill>,
    pub too_large: Vec<ReadySkill>,
}

fn section(ReadySkill { pick, loaded }: &ReadySkill) -> String {
    let LoadedSkill {
        skill,
        body,
        resources,
        ..
    } = loaded;
    let mut lines = vec![
        format!("## {}", markdown_value(&skill.name)),
        String::new(),
        format!("- Why it is here: {}", pick.reason),
        format!(
            "- Directory for relative paths: {}",
            markdown_value(&skill.directory)
        ),
    ];
    if !resources.is_empty() {
        let files: Vec<_> = resources.iter().map(|path| markdown_value(path)).collect();
        lines.push(format!(
            "- More files, read with `skill({{ name: {}, resource: \"<path>\" }})`: {}",
            json::quote(&skill.name),
            files.join(", ")
        ));
    }
    lines.push(String::new());
    lines.push(body.clone());
    lines.join("\n")
}

/// Author text goes in verbatim or not at all; a skill that does not fit is only named.
pub fn render_skill_delivery(ready: Vec<ReadySkill>, max_tokens: usize) -> RenderedDelivery {
    let mut included = Vec::new();
    let mut too_large: Vec<ReadySkill> = Vec::new();
    let mut sections = Vec::new();
    let mut used = 0;
    for entry in ready {
        let text = section(&entry);
        let tokens = estimate_tokens(&text, PROFILE_4).tokens as usize;
        if used + tokens > max_tokens {
            too_large.push(entry);
            continue;
        }
        used += tokens;
        included.push(entry);
        sections.push(text);
    }
    if !too_large.is_empty() {
        let mut lines = vec![
            "## Matching skills that are not loaded".to_owned(),
            String::new(),
            "These also match, but are too long to add here. Load one with `skill({ name })` before the part of the work it covers.".to_owned(),
            String::new(),
        ];
        lines.extend(too_large.iter().map(|ReadySkill { pick, .. }| {
            format!("- {}: {}", markdown_value(&pick.name), pick.reason)
        }));
        sections.push(lines.join("\n"));
    }
    let text = (!sections.is_empty()).then(|| {
        let intro = prompt!("skill-delivery.md", trim).into_owned();
        std::iter::once(intro)
            .chain(sections)
            .collect::<Vec<_>>()
            .join("\n\n")
    });
    RenderedDelivery {
        text,
        included,
        too_large,
    }
}

/// What a message keeps of a skill it added.
pub fn delivery_reference(loaded: &LoadedSkill) -> SkillReference {
    SkillReference {
        name: loaded.skill.name.clone(),
        revision: loaded.revision.clone(),
        directory: loaded.skill.directory.clone(),
        resources: loaded.resources.clone(),
        trust: loaded.skill.trust,
        version: loaded.skill.version.clone(),
    }
}
