//! Asks a model which installed skills fit a situation.

use std::collections::HashMap;

use fl_base::json::JsonObject;
use fl_base::markdown::{markdown_data, markdown_value};
use fl_base::strings::one_line;
use fl_base::{Abort, BoxFuture, Error, Result, prompt};
use fl_events::provider::StructuredOutputFormat;
use fl_events::usage::Usage;
use fl_proto::skills::SkillCard;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::inference::{SkillModel, SkillQuestion, ask_for_json};
use crate::schema::Skill;

#[derive(Deserialize)]
struct Candidate {
    skill: String,
    reason: String,
    apply: bool,
}

#[derive(Deserialize)]
struct Answer {
    candidates: Vec<Candidate>,
}

/// A skill the model chose, with its reason.
#[derive(Debug, Clone, PartialEq)]
pub struct SkillPick {
    pub name: String,
    pub reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speaker {
    User,
    Assistant,
}

/// One message of the recent exchange.
#[derive(Debug, Clone, PartialEq)]
pub struct ConversationEntry {
    pub role: Speaker,
    pub text: String,
}

pub struct ScoutSituation {
    /// Who receives the skills, so reply style and execution skills reach the right agent.
    pub recipient: String,
    pub conversation: Vec<ConversationEntry>,
    pub active: Vec<String>,
    /// What has just been asked, such as a user message or a need stated by the agent.
    pub title: String,
    pub text: String,
}

pub(crate) fn object(schema: Value) -> JsonObject {
    match schema {
        Value::Object(fields) => fields,
        _ => JsonObject::new(),
    }
}

fn format() -> StructuredOutputFormat {
    let item = json!({
        "type": "object",
        "properties": {
            "skill": { "type": "string" },
            "reason": { "type": "string" },
            "apply": { "type": "boolean" },
        },
        "required": ["skill", "reason", "apply"],
        "additionalProperties": false,
    });
    StructuredOutputFormat {
        name: "skill_selection".into(),
        strict: true,
        schema: object(json!({
            "type": "object",
            "properties": { "candidates": { "type": "array", "items": item } },
            "required": ["candidates"],
            "additionalProperties": false,
        })),
    }
}

fn candidate(skill: &Skill, card: Option<&SkillCard>) -> String {
    let mut lines = vec![
        format!("### {}", markdown_value(&skill.name)),
        String::new(),
        one_line(&skill.description),
    ];
    if let Some(card) = card {
        if let Some(when) = &card.when {
            lines.extend([String::new(), one_line(when)]);
        }
        lines.push(String::new());
        lines.push(format!("What it changes: {}", one_line(&card.changes)));
        lines.extend([String::new(), "Right for:".to_owned()]);
        let bullet = |text: &String| format!("- {}", one_line(text));
        lines.extend(card.situations.iter().map(bullet));
        if !card.not_for.is_empty() {
            lines.extend([String::new(), "Wrong for:".to_owned()]);
            lines.extend(card.not_for.iter().map(bullet));
        }
        if !card.closest.is_empty() {
            lines.extend([String::new(), "Easily confused with:".to_owned()]);
            lines.extend(card.closest.iter().map(|near| {
                format!(
                    "- {}: {}",
                    markdown_value(&near.skill),
                    one_line(&near.difference)
                )
            }));
        }
    }
    lines.join("\n")
}

fn situation_text(situation: &ScoutSituation) -> String {
    let active: Vec<_> = situation.active.iter().map(|n| markdown_value(n)).collect();
    let active = if active.is_empty() {
        "none".to_owned()
    } else {
        active.join(", ")
    };
    let mut lines = vec![
        "# Situation".to_owned(),
        String::new(),
        format!("Recipient: {}", situation.recipient),
        String::new(),
        format!("Already active skills: {active}"),
        String::new(),
    ];
    lines.extend(situation.conversation.iter().map(|entry| {
        let title = match entry.role {
            Speaker::User => "Earlier user message",
            Speaker::Assistant => "Earlier agent reply",
        };
        markdown_data(title, &[], &entry.text)
    }));
    lines.push(markdown_data(&situation.title, &[], &situation.text));
    lines.join("\n")
}

/// Asks a model only to choose. Names outside the installed list are discarded.
pub fn scout_skills<'a>(
    target: &'a SkillModel,
    skills: &'a [Skill],
    cards: &'a HashMap<String, SkillCard>,
    situation: &'a ScoutSituation,
    on_usage: &'a (dyn Fn(Usage, f64) + Send + Sync),
    signal: &'a Abort,
) -> BoxFuture<'a, Result<Vec<SkillPick>>> {
    Box::pin(async move {
        let mut system = vec![
            prompt!("skill-scout.md", trim).into_owned(),
            "## Installed skills".to_owned(),
        ];
        system.extend(skills.iter().map(|s| candidate(s, cards.get(&s.name))));
        let question = SkillQuestion {
            system: system.join("\n\n"),
            data: situation_text(situation),
            cache_key: "flecten:skill-scout",
            format: format(),
            on_usage,
            on_start: None,
        };
        let parse = |value: Value| {
            Answer::deserialize(&value).map_err(Error::from)?;
            Ok(value)
        };
        let value = ask_for_json(target, question, &parse, signal).await?;
        let answer: Answer = fl_base::json::from_value(value)?;
        let mut picks: Vec<SkillPick> = Vec::new();
        for Candidate {
            skill,
            reason,
            apply,
        } in answer.candidates
        {
            let known = skills.iter().any(|s| s.name == skill);
            if apply && known && !picks.iter().any(|pick| pick.name == skill) {
                picks.push(SkillPick {
                    name: skill,
                    reason: one_line(&reason),
                });
            }
        }
        Ok(picks)
    })
}
