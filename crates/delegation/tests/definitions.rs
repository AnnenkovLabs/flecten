use std::fs;
use std::path::Path;
use std::sync::Arc;

use fl_base::testing::temp_dir;
use fl_delegation::subagents::{
    CreateSubagentRuntimeOptions, MAX_SUBAGENT_DEFINITION_BYTES, SubagentRegistry,
    builtin_subagent_specs, create_subagent_runtime, load_subagent_definitions,
    merge_subagent_specs, parse_subagent_result,
};
use fl_events::approval::{PermissionAction, PermissionPolicy, PermissionRule};
use fl_events::subagent::{SubagentBudget, SubagentSource, SubagentSpec};
use serde_json::{Value, json};

use crate::support::{Tools, answer, child, spec};

fn markdown(name: &str) -> String {
    format!(
        "---\nname: {name}\ndescription: \" Finds things \"\nmodel: child-model\nprovider: child-provider\n\
         allowed-tools:\n  - read\n  - grep\npermissions:\n  - action: read\n    policy: allow\n\
         budget:\n  maxTurns: 7\n  maxTokens: 2000\nisolation: worktree\n---\n\nYou are a subagent.\n"
    )
}

fn definition(name: &str) -> Value {
    json!({
        "name": name,
        "description": "Loaded from JSON",
        "allowedTools": ["read"],
        "permissions": [{"action": "read", "policy": "allow"}],
        "systemPrompt": "You are the JSON subagent.",
    })
}

fn load(directory: &Path) -> Result<Vec<SubagentSpec>, String> {
    let found =
        load_subagent_definitions(&[directory.to_owned()]).map_err(|error| error.message)?;
    match found.broken.into_iter().next() {
        Some(file) => Err(file.message),
        None => Ok(found.specs),
    }
}

/// The error of one wrong file.
fn refused(file: &str, text: &str) -> String {
    let folder = temp_dir();
    let path = folder.join(file);
    fs::write(&path, text).unwrap();
    let error = load(&folder).expect_err("a refusal");
    let start = format!("subagent definition {}: ", path.display());
    error
        .strip_prefix(&start)
        .unwrap_or_else(|| panic!("{error}"))
        .to_owned()
}

#[test]
fn markdown_and_json_files_become_kinds_in_the_order_of_their_paths() {
    let folder = temp_dir();
    fs::write(folder.join("scout.md"), markdown("scout")).unwrap();
    fs::write(
        folder.join("planner.json"),
        definition("planner").to_string(),
    )
    .unwrap();
    fs::write(folder.join("README.md"), "not a kind").unwrap();
    let missing = folder.join("missing");
    let specs = load_subagent_definitions(&[folder.to_path_buf(), missing])
        .unwrap()
        .specs;
    let [planner, scout] = &specs[..] else {
        panic!("two kinds")
    };
    assert_eq!(
        (planner.id.as_str(), planner.budget),
        ("planner", SubagentBudget::default())
    );
    assert_eq!((scout.id.as_str(), scout.name.as_str()), ("scout", "scout"));
    assert_eq!(scout.description, "Finds things");
    assert!(
        scout
            .system_prompt
            .starts_with("You are a subagent.\n\nReturn only JSON")
    );
    assert_eq!(scout.allowed_tools, ["read", "grep"]);
    assert_eq!(scout.model.as_deref(), Some("child-model"));
    assert_eq!(scout.provider.as_deref(), Some("child-provider"));
    let rule = PermissionRule::new(PermissionAction::Read, PermissionPolicy::Allow);
    assert_eq!(scout.permissions, [rule]);
    assert_eq!(
        (scout.budget.max_turns, scout.budget.max_tokens),
        (Some(7), Some(2000))
    );
    assert!(scout.isolated && !planner.isolated);
    assert_eq!(scout.source, Some(SubagentSource::Definition));
    let result = parse_subagent_result(scout, r#"{"summary":"ok","verdict":"pass"}"#);
    assert_eq!(result.unwrap(), json!({"summary": "ok", "verdict": "pass"}));
}

#[test]
fn zero_turns_or_tokens_mean_no_limit() {
    let folder = temp_dir();
    let mut zero = definition("zero");
    zero["budget"] = json!({"maxTurns": 0, "maxTokens": 0, "maxCost": 1});
    fs::write(folder.join("zero.json"), zero.to_string()).unwrap();
    let budget = load(&folder).unwrap()[0].budget;
    assert_eq!(
        budget,
        SubagentBudget {
            max_cost: Some(1.0),
            ..SubagentBudget::default()
        }
    );
}

#[test]
fn a_wrong_file_is_named_with_everything_that_is_wrong_in_it() {
    let error = refused(
        "broken.md",
        "---\nname: broken\ndescription: x\n---\nbody\n",
    );
    assert!(error.contains("allowed-tools: Invalid input: expected array, received undefined"));
    assert!(error.contains("permissions: Invalid input: expected array, received undefined"));

    let wrong = json!({
        "name": "Not Kebab",
        "description": " ",
        "allowedTools": [],
        "permissions": [{"action": "fly", "policy": "allow", "bad": 1}],
        "budget": {"maxTurns": -1, "maxTokens": 1.5, "maxCost": 0},
        "isolation": "docker",
        "systemPrompt": "x",
        "extra": 1,
    });
    let error = refused("wrong.json", &wrong.to_string());
    for part in [
        "name: name must be kebab-case",
        "description: Too small: expected string to have >=1 characters",
        "allowedTools: Too small: expected array to have >=1 items",
        "permissions.0.action: Invalid option: expected one of \"read\"|\"write\"|\"shell\"|",
        "permissions.0: Unrecognized key: \"bad\"",
        "budget.maxTurns: Too small: expected number to be >=0",
        "budget.maxTokens: Invalid input: expected int, received number",
        "budget.maxCost: Too small: expected number to be >0",
        "isolation: Invalid input: expected \"worktree\"",
        "(root): Unrecognized key: \"extra\"",
    ] {
        assert!(error.contains(part), "{part} is not in {error}");
    }
}

#[test]
fn a_file_that_is_no_definition_says_why() {
    let error = refused("plain.md", "Only text.");
    assert_eq!(error, "Markdown needs YAML frontmatter between --- lines");
    assert!(refused("yaml.md", "---\na: [\n---\nbody").starts_with("invalid YAML: "));
    assert!(refused("text.json", "{").starts_with("invalid JSON: "));
    let empty = markdown("empty").replace("You are a subagent.", " ");
    assert_eq!(
        refused("empty.md", &empty),
        "system prompt body is required"
    );
    let other = refused("scout.md", &markdown("other"));
    assert_eq!(other, "name \"other\" must match file name \"scout\"");
    let long = " ".repeat(MAX_SUBAGENT_DEFINITION_BYTES as usize + 1);
    assert_eq!(refused("long.md", &long), "exceeds 262144 bytes");
}

#[cfg(unix)]
#[test]
fn a_link_out_of_the_folder_is_refused() {
    let (outside, folder) = (temp_dir(), temp_dir());
    let file = outside.join("escape.md");
    fs::write(&file, markdown("escape")).unwrap();
    std::os::unix::fs::symlink(&file, folder.join("escape.md")).unwrap();
    assert!(
        load(&folder)
            .unwrap_err()
            .ends_with("must be a regular file")
    );
}

#[test]
fn a_definition_replaces_a_built_in_kind_but_never_another_definition() {
    let (first, second) = (temp_dir(), temp_dir());
    fs::write(first.join("explore.md"), markdown("explore")).unwrap();
    let runtime = create_subagent_runtime(CreateSubagentRuntimeOptions {
        specs: None,
        definitions: Vec::new(),
        directories: vec![first.to_path_buf()],
        run_child: child(|_| async { Ok(answer("{}")) }),
        tools: None,
    })
    .unwrap();
    let ids: Vec<String> = runtime
        .registry
        .list()
        .iter()
        .map(|kind| kind.id.clone())
        .collect();
    assert_eq!(ids, ["explore", "implement", "review"]);
    let explore = runtime.registry.get(" Explore ").unwrap();
    assert_eq!(explore.source, Some(SubagentSource::Definition));

    fs::write(second.join("explore.md"), markdown("explore")).unwrap();
    let folders = [first.to_path_buf(), second.to_path_buf()];
    let found = load_subagent_definitions(&folders).unwrap();
    let error = &found.broken[0].message;
    assert!(
        error.starts_with("duplicate subagent definition: explore ("),
        "{error}"
    );
    assert_eq!(found.specs.len(), 1);
    let named = |file: &str| SubagentSpec {
        source_path: Some(file.to_owned()),
        ..spec("scout")
    };
    let twice = merge_subagent_specs(builtin_subagent_specs(), vec![named("a"), named("b")]);
    assert_eq!(
        twice.unwrap_err().message,
        "duplicate subagent definition: scout (a, b)"
    );
    let same = SubagentRegistry::new(vec![spec("scout"), spec("scout")]);
    assert_eq!(
        same.unwrap_err().message,
        "subagent already registered: scout"
    );
}

#[test]
fn a_broken_file_costs_its_own_kind_and_no_built_in_one_takes_its_place() {
    let folder = temp_dir();
    fs::write(folder.join("explore.md"), "Only text.").unwrap();
    let flying = markdown("flying").replace("  - grep", "  - fly");
    fs::write(folder.join("flying.md"), flying).unwrap();
    fs::write(folder.join("scout.md"), markdown("scout")).unwrap();
    let runtime = create_subagent_runtime(CreateSubagentRuntimeOptions {
        specs: None,
        definitions: Vec::new(),
        directories: vec![folder.to_path_buf()],
        run_child: child(|_| async { Ok(answer("{}")) }),
        tools: Some(Arc::new(Tools(vec![
            "read",
            "media_read",
            "grep",
            "glob",
            "lsp",
            "web_fetch",
            "write",
            "edit",
            "apply_patch",
            "bash",
            "terminal",
            "jobs",
            "todo",
        ]))),
    })
    .unwrap();
    assert!(runtime.registry.get("explore").is_none());
    assert!(runtime.registry.get("flying").is_none());
    assert!(runtime.registry.get("scout").is_some());
    assert_eq!(runtime.registry.broken.len(), 2);
}
