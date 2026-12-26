//! Has a model describe one skill against all the others.

use fl_base::markdown::{markdown_code, markdown_value};
use fl_base::strings::one_line;
use fl_base::{Abort, BoxFuture, Error, Result, prompt};
use fl_events::provider::StructuredOutputFormat;
use fl_events::usage::Usage;
use fl_proto::skills::SkillCard;
use serde_json::{Value, json};

use crate::inference::{SkillModel, SkillQuestion, ask_for_json};
use crate::load::load_skill;
use crate::schema::Skill;
use crate::scout::object;

fn format() -> StructuredOutputFormat {
    let texts = json!({ "type": "array", "items": { "type": "string" } });
    let near = json!({
        "type": "object",
        "properties": { "skill": { "type": "string" }, "difference": { "type": "string" } },
        "required": ["skill", "difference"],
        "additionalProperties": false,
    });
    StructuredOutputFormat {
        name: "skill_card".into(),
        strict: true,
        schema: object(json!({
            "type": "object",
            "properties": {
                "situations": texts,
                "changes": { "type": "string" },
                "notFor": texts,
                "closest": { "type": "array", "items": near },
                "when": { "type": "string" },
            },
            "required": ["situations", "changes", "notFor", "closest", "when"],
            "additionalProperties": false,
        })),
    }
}

fn card_of(value: &Value) -> Result<SkillCard> {
    let card =
        SkillCard::parse(value.clone()).map_err(|issue| Error::invalid(issue.to_string()))?;
    if card.when.is_none() {
        return Err(Error::invalid("when: Invalid input: expected string"));
    }
    Ok(card)
}

/// Describes one skill. The installed list is the same cached prefix for every card.
pub fn write_skill_card<'a>(
    target: &'a SkillModel,
    skill: &'a Skill,
    installed: &'a [Skill],
    on_usage: &'a (dyn Fn(Usage) + Send + Sync),
    on_start: &'a (dyn Fn() + Send + Sync),
    signal: &'a Abort,
) -> BoxFuture<'a, Result<SkillCard>> {
    Box::pin(async move {
        let loaded = load_skill(skill).await?;
        let list: Vec<_> = installed
            .iter()
            .map(|entry| {
                let name = markdown_value(&entry.name);
                format!("- {name}: {}", one_line(&entry.description))
            })
            .collect();
        let system = [
            prompt!("skill-card.md", trim).into_owned(),
            "## Installed skills".to_owned(),
            list.join("\n"),
        ]
        .join("\n\n");
        let data = [
            "# Skill to describe".to_owned(),
            format!("Name: {}", markdown_value(&skill.name)),
            format!("Description: {}", one_line(&skill.description)),
            "## Skill text".to_owned(),
            markdown_code(&loaded.body, "markdown"),
        ]
        .join("\n\n");
        let usage = move |usage: Usage, _: f64| on_usage(usage);
        let question = SkillQuestion {
            system,
            data,
            cache_key: "flecten:skill-cards",
            format: format(),
            on_usage: &usage,
            on_start: Some(on_start),
        };
        let parse = |value: Value| card_of(&value).map(|_| value);
        let value = ask_for_json(target, question, &parse, signal).await?;
        let mut card = card_of(&value)?;
        card.closest.retain(|near| {
            near.skill != skill.name && installed.iter().any(|s| s.name == near.skill)
        });
        Ok(card)
    })
}
