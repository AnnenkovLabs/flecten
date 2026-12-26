use std::path::Path;

use fl_base::testing::temp_dir;
use fl_context::InstructionLocations;
use fl_events::provider::ToolSchema;
use fl_prompt::*;

fn only(project: Vec<std::path::PathBuf>) -> InstructionLocations {
    InstructionLocations {
        managed: Some(Vec::new()),
        user: Some(Vec::new()),
        project: Some(project),
        local: Some(Vec::new()),
        nested: Some(false),
        ..InstructionLocations::default()
    }
}

fn tool(name: &str) -> ToolSchema {
    serde_json::from_value(serde_json::json!({
        "name": name, "description": "d", "parameters": { "type": "object" }
    }))
    .unwrap()
}

#[test]
fn version_ignores_white_space_only() {
    assert_eq!(
        prompt_version("Rule A\n\n  more"),
        prompt_version("Rule A more")
    );
    assert_ne!(prompt_version("Rule A"), prompt_version("Rule B"));
    assert_eq!(prompt_version("x").len(), 19);
}

#[tokio::test]
async fn parts_follow_the_order_and_the_stamp_records_them() {
    let dir = temp_dir();
    let cwd: &Path = &dir;
    std::fs::write(cwd.join("AGENTS.md"), "PROJECT RULE").unwrap();
    let options = BuildPromptOptions {
        sections: vec![PromptSection::from("SKILLS".to_owned())],
        tools: Some(vec![tool("batch_exec"), tool("memory")]),
        instructions: only(vec![cwd.join("AGENTS.md")]),
        ..BuildPromptOptions::default()
    };
    let built = build_prompt(cwd, options.clone()).await.unwrap();
    let ids: Vec<&str> = built
        .budget
        .parts
        .iter()
        .map(|part| part.id.as_str())
        .collect();
    for id in [
        "base",
        "response-format",
        "batch-exec",
        "memory",
        "instructions",
        "environment",
    ] {
        assert!(ids.contains(&id), "{id} in {ids:?}");
    }
    assert!(built.system.find("PROJECT RULE") < built.system.find("SKILLS"));
    assert!(built.system.find("SKILLS") < built.system.find("# Environment"));
    assert!(
        built
            .system_dynamic
            .starts_with("# Environment\n\nWorking directory: ")
    );
    assert!(!built.system_static.contains("# Environment"));
    let stamp = prompt_stamp(&built, 32_000);
    assert!(stamp.base.starts_with("base-") && stamp.base.len() == 17);
    assert_eq!(stamp.instructions.unwrap().sources.len(), 1);

    let without = BuildPromptOptions {
        tools: None,
        ..options
    };
    let plain = build_prompt(cwd, without).await.unwrap();
    assert_ne!(plain.hash, built.hash);

    let projectless = BuildPromptOptions {
        project_root: Some(None),
        headless: true,
        instructions: only(vec![cwd.join("AGENTS.md")]),
        ..BuildPromptOptions::default()
    };
    let built = build_prompt(cwd, projectless).await.unwrap();
    assert!(!built.system.contains("PROJECT RULE"));
    assert!(
        built
            .budget
            .parts
            .iter()
            .any(|part| part.id == "projectless")
    );
    assert!(
        !built
            .budget
            .parts
            .iter()
            .any(|part| part.id == "response-format")
    );
}

#[tokio::test]
async fn a_run_without_the_app_gets_the_prompt_of_its_kind_of_model() {
    use fl_events::prompt_stamp::HarnessArchetype::{FrontierMinimal, GuidedSmall};
    let dir = temp_dir();
    let build = |archetype, benchmark, names: &[&str]| BuildPromptOptions {
        headless: true,
        benchmark,
        archetype: Some(archetype),
        tools: Some(names.iter().map(|name| tool(name)).collect()),
        instructions: only(Vec::new()),
        ..BuildPromptOptions::default()
    };
    let frontier = build(FrontierMinimal, true, &["batch_exec", "read"]);
    let frontier = build_prompt(&dir, frontier).await.unwrap();
    for text in ["preflight context", "autonomous coding agent"] {
        assert!(frontier.system.contains(text), "{text}");
    }
    let example = "mapLimit(paths, 8, (p) => read(p))";
    assert!(frontier.system_static.contains(example));
    let guided = build_prompt(&dir, build(GuidedSmall, false, &["read", "edit"]))
        .await
        .unwrap();
    assert!(guided.system.contains("3-line plan"));
    assert!(!guided.system_static.contains("Batching with `batch_exec`"));
}
