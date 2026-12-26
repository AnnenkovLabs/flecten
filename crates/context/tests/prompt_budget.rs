use std::sync::Arc;

use fl_context::*;
use fl_ports::PromptTextPart;

fn part(id: &str, text: String, required: bool) -> PromptBudgetPart {
    PromptBudgetPart {
        id: id.to_owned(),
        part: PromptTextPart {
            text,
            ..PromptTextPart::default()
        },
        required,
        ..PromptBudgetPart::default()
    }
}

#[test]
fn trims_optional_parts_and_keeps_required_ones() {
    let rules = "rule ".repeat(100);
    let mut shrinking = part("skills", "s".repeat(4000), false);
    shrinking.fit = Some(Arc::new(|chars| "s".repeat(chars.clamp(10, 4000))));
    let parts = [
        part("rules", rules.clone(), true),
        part("map", "m😀".repeat(2000), false),
        shrinking,
        part("late", "l".repeat(4000), false),
    ];
    let result = prompt_budget(&parts, Some(400), None);
    assert!(result.text.starts_with(rules.trim()));
    assert!(result.tokens <= 400);
    assert_eq!(result.omitted, ["late"]);
    assert_eq!(result.trimmed, ["map", "skills"]);
    assert!(result.text.contains("<!-- prompt budget omitted: late -->"));
    assert!(!result.over_budget);

    let over = prompt_budget(&parts[..1], Some(10), None);
    assert!(over.over_budget);
    assert!(over.text.contains("prompt budget exceeded"));
}

#[test]
fn splits_static_and_dynamic_parts() {
    let text = |text: &str, dynamic| PromptTextPart {
        text: text.to_owned(),
        dynamic,
        ..PromptTextPart::default()
    };
    let split = split_system_parts("all", &[text("a", false), text("b", true)]);
    assert_eq!(
        (split.static_text.as_str(), split.dynamic_text.as_str()),
        ("a", "b")
    );
    assert_eq!(
        split_system_parts("all", &[text("a", false)]).static_text,
        "all"
    );
}

#[test]
fn tool_schemas_take_room_and_changing_parts_go_last() {
    let mut schemas = part("tool-schemas", "T".repeat(2_000), true);
    schemas.external = true;
    let base = || part("base", "B".repeat(400), true);
    let skills = || part("skills", "S".repeat(2_000), false);
    assert!(
        prompt_budget(&[base(), skills()], Some(700), None)
            .trimmed
            .is_empty()
    );
    let shared = prompt_budget(&[base(), schemas, skills()], Some(700), None);
    assert_eq!(shared.trimmed, ["skills"]);
    assert!(shared.external_tokens > 0 && !shared.text.contains("TTTT"));

    let mut environment = part("environment", "# Environment".to_owned(), true);
    environment.part.dynamic = true;
    let map = part("repo-map", "## Repository Map".to_owned(), false);
    let ordered = prompt_budget(&[base(), environment, map], Some(2_000), None);
    assert!(ordered.text.find("## Repository Map") < ordered.text.find("# Environment"));
    assert!(ordered.blocks.last().is_some_and(|block| block.dynamic));
}

#[test]
fn a_list_that_can_shrink_is_never_left_out() {
    let names = |chars: usize| format!("NAMES {}", "d".repeat(chars.clamp(6, 40_000) - 6));
    let mut skills = part("skills", names(40_000), false);
    skills.fit = Some(Arc::new(names));
    let mut servers = part("mcp", format!("SERVERS{}", "s".repeat(40_000)), false);
    servers.fit = Some(Arc::new(|_| "SERVERS".to_owned()));
    let map = part("map", "M".repeat(40_000), false);
    let base = part("base", "BASE".to_owned(), true);
    let fitted = prompt_budget(&[base, map, skills, servers], Some(1_000), None);
    assert!(fitted.text.contains("NAMES") && fitted.text.contains("SERVERS"));
    assert!(fitted.omitted.is_empty() && !fitted.over_budget);
}
